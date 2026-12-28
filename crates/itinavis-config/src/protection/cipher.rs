//! Wrap a random workspace key once per password change. Each settings file
//! uses a fresh nonce and authenticates its own name so files cannot be swapped.
use ring::{
    aead, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::{io, num::NonZeroU32};
use zeroize::Zeroizing;

pub(super) type Key = Zeroizing<[u8; 32]>;
pub(super) const MAGIC: &[u8] = b"ITINAVIS-DATA-1\0";
const HEADER: &[u8] = b"ITINAVIS-KEY-1\0";
const SALT_LEN: usize = 16;
pub(super) const OVERHEAD: usize = MAGIC.len() + 12 + 16;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Phase {
    Enabling = 1,
    Protected = 2,
    Removing = 3,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("secure random source unavailable"))?;
    Ok(bytes)
}

pub(super) fn generate() -> io::Result<Key> {
    random().map(Zeroizing::new)
}

fn derive(password: &str, salt: &[u8]) -> Key {
    let mut key = Key::default();
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        salt,
        password.as_bytes(),
        key.as_mut(),
    );
    key
}

fn cipher(key: &Key) -> io::Result<aead::LessSafeKey> {
    aead::UnboundKey::new(&aead::AES_256_GCM, key.as_ref())
        .map(aead::LessSafeKey::new)
        .map_err(|_| invalid())
}

fn seal(key: &Key, aad: &[u8], data: &[u8]) -> io::Result<Vec<u8>> {
    let nonce = random::<12>()?;
    let mut body = Zeroizing::new(data.to_vec());
    cipher(key)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(aad),
            &mut *body,
        )
        .map_err(|_| invalid())?;
    Ok([nonce.as_slice(), body.as_slice()].concat())
}

fn open(key: &Key, aad: &[u8], data: &[u8]) -> io::Result<Vec<u8>> {
    let (nonce, text) = data.split_at_checked(12).ok_or_else(invalid)?;
    let mut body = Zeroizing::new(text.to_vec());
    let plain = cipher(key)?
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid())?,
            aead::Aad::from(aad),
            &mut body,
        )
        .map_err(|_| invalid())?;
    Ok(plain.to_vec())
}

pub(super) fn wrap(password: &str, phase: Phase, key: &Key) -> io::Result<Vec<u8>> {
    if password.chars().count() < 8 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let salt = random::<SALT_LEN>()?;
    let mut header = [HEADER, &[phase as u8], &salt].concat();
    let wrapped = seal(&derive(password, &salt), &header, key.as_ref())?;
    header.extend_from_slice(&wrapped);
    Ok(header)
}

pub(super) fn unwrap(password: &str, bytes: &[u8]) -> io::Result<(Phase, Key)> {
    let (header, wrapped) = bytes
        .split_at_checked(HEADER.len() + 1 + SALT_LEN)
        .ok_or_else(invalid)?;
    if !header.starts_with(HEADER) || wrapped.len() != 12 + 32 + 16 {
        return Err(invalid());
    }
    let phase = match header[HEADER.len()] {
        1 => Phase::Enabling,
        2 => Phase::Protected,
        3 => Phase::Removing,
        _ => return Err(invalid()),
    };
    let secret = derive(password, &header[HEADER.len() + 1..]);
    let data = Zeroizing::new(
        open(&secret, header, wrapped).map_err(|_| io::ErrorKind::PermissionDenied)?,
    );
    let mut key = Key::default();
    key.copy_from_slice(&data);
    Ok((phase, key))
}

pub(super) fn encrypt(key: &Key, name: &str, bytes: &[u8]) -> io::Result<Vec<u8>> {
    Ok([MAGIC, &seal(key, name.as_bytes(), bytes)?].concat())
}

pub(super) fn decrypt(key: &Key, name: &str, bytes: &[u8]) -> io::Result<Vec<u8>> {
    open(
        key,
        name.as_bytes(),
        bytes.strip_prefix(MAGIC).ok_or_else(invalid)?,
    )
}
