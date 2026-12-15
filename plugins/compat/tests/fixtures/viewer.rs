//! WLX test fixture. Return a native child and close the test window immediately.
use std::ffi::c_void;
type Window = *mut c_void;
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(ex:u32, class:*const u16, title:*const u16, style:u32, x:i32,y:i32,w:i32,h:i32,parent:Window, menu:Window,instance:Window,data:Window)->Window;
    fn PostMessageW(parent:Window,message:u32,w:usize,l:isize)->i32;
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ListLoadW(parent:Window, file:*const u16, _:i32)->Window {
    let class:Vec<_>="STATIC\0".encode_utf16().collect();
    let null=std::ptr::null_mut();
    let child=unsafe{CreateWindowExW(0,class.as_ptr(),file,0x50000000,0,0,80,40,parent,null,null,null)};
    unsafe{PostMessageW(parent,0x10,0,0);}
    child
}
