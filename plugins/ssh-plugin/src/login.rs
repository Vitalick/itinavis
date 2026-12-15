//! An in-flight login owns its reply endpoints. Releasing it closes the
//! event receiver, which cancels the SSH handshake even during a prompt.
use super::{Connection, Error, store};
use async_channel::{Receiver, Sender, bounded};
use itinavis_ssh::{Answer, Challenge, Guide, LoginEvent, ManagedKey, Transport};
use itinavis_ssh_api::wire::{Event, Open, Response};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use zeroize::Zeroizing;
type Secret = Zeroizing<String>;

enum Waiting {
    Prompt(Sender<Answer>),
    Unlock(Sender<Option<Secret>>),
    Challenge(Sender<Zeroizing<Vec<String>>>),
}

pub(super) struct Pending {
    runtime: tokio::runtime::Runtime,
    login: Receiver<LoginEvent>,
    challenge: Receiver<Challenge>,
    unlock: Receiver<(usize, Secret, Sender<Option<Secret>>)>,
    result: Receiver<Result<Connection, Error>>,
    waiting: Mutex<Option<Waiting>>,
}
impl Pending {
    pub fn start(mut open: Open, via: Option<Arc<Connection>>) -> io::Result<Self> {
        let (events, login) = bounded(8);
        let (requests, challenge) = bounded(1);
        let (keys, unlock) = bounded(1);
        let (done, result) = bounded(1);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        if open.challenges {
            open.options.challenges = Some(requests);
        }
        let guide = open.guide.map(|g| Guide {
            method: g.method,
            host: g.host,
            keys: g.keys,
            preferred: g.preferred,
            events: events.clone(),
            managed: g
                .managed
                .into_iter()
                .enumerate()
                .map(|(index, (id, name, fingerprint))| {
                    let keys = keys.clone();
                    ManagedKey {
                        id,
                        name,
                        fingerprint,
                        unlock: Box::new(move |password| {
                            let (tx, rx) = bounded(1);
                            keys.send_blocking((index, Zeroizing::new(password.to_owned()), tx))
                                .ok()?;
                            rx.recv_blocking().ok()?
                        }),
                    }
                })
                .collect(),
        });
        std::thread::Builder::new()
            .name("ssh-login".into())
            .spawn(move || {
                let transport = Transport {
                    connect_timeout_secs: open.connect_timeout_secs,
                    keepalive_secs: open.keepalive_secs,
                    keepalive_max: open.keepalive_max,
                    nodelay: open.nodelay,
                    compression: open.compression,
                    address_family: open.address_family,
                    forwards: &open.forwards,
                };
                let connected = Connection::open_with_trust(
                    open.options,
                    via.as_deref(),
                    guide,
                    transport,
                    open.trust,
                );
                let _ = done.send_blocking(connected);
                // Only close after the last stage/accepted event was enqueued.
                // HostKey may keep another sender after authentication.
                events.close();
            })?;
        Ok(Self {
            runtime,
            login,
            challenge,
            unlock,
            result,
            waiting: Mutex::new(None),
        })
    }

    pub fn waiting(&self) -> Result<(), Error> {
        if self.login.is_closed() {
            return match self.result.try_recv() {
                Ok(Err(error)) => Err(error),
                _ => Err(Error::Cancelled),
            };
        }
        Ok(())
    }

    pub fn next(&self, reply: Option<Response>) -> Result<Event, Error> {
        let mut waiting = self.waiting.try_lock().map_err(|_| Error::Cancelled)?;
        if waiting.is_some() {
            self.waiting()?;
        }
        match (waiting.take(), reply) {
            (None, None) => {}
            (Some(Waiting::Prompt(tx)), Some(Response::Answer(a))) => {
                tx.try_send(a).map_err(|_| Error::Cancelled)?
            }
            (Some(Waiting::Unlock(tx)), Some(Response::Unlock(k))) => {
                tx.try_send(k).map_err(|_| Error::Cancelled)?
            }
            (Some(Waiting::Challenge(tx)), Some(Response::Challenge(a))) => {
                tx.try_send(a).map_err(|_| Error::Cancelled)?
            }
            _ => return Err(Error::Cancelled),
        }
        // Drain ordered login events before delivering the final connection.
        self.runtime.block_on(async{
            tokio::select!{
                biased;
                message = self.login.recv()=> {
                    let Ok(event)=message else {
                        return self.result.recv().await.map_err(|_|Error::Cancelled)?.map(|c|Event::Connected(store(c)));
                    };
                    Ok(match event {
                    LoginEvent::Stage(stage)=>Event::Stage(stage),
                    LoginEvent::EncryptedKey(k)=>Event::EncryptedKey(k),
                    LoginEvent::Methods{password,key,interactive}=>Event::Methods{password,key,interactive},
                    LoginEvent::Accepted(m,f)=>Event::Accepted(m,f),
                    LoginEvent::Prompt(p,tx)=>{*waiting=Some(Waiting::Prompt(tx)); Event::Prompt(p)},
                    })
                },
                Ok((id, pass, tx)) = self.unlock.recv()=>{
                    *waiting=Some(Waiting::Unlock(tx));
                    Ok(Event::Unlock(id,pass))
                },
                Ok(q)=self.challenge.recv()=>{
                    *waiting=Some(Waiting::Challenge(q.reply));
                    Ok(Event::Challenge(q.instructions,q.prompts))
                },
                // Return control regularly so the host can cancel an idle login.
                _=tokio::time::sleep(Duration::from_millis(100))=>Ok(Event::Wait),
            }
        })
    }
}
