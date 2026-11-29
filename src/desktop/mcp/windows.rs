use std::{io, mem::size_of, ptr};

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_PIPE_BUSY, HLOCAL, LocalFree};
use windows_sys::Win32::Security::{
    Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    },
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::*;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

struct Local(HLOCAL);

impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn current_sid() -> io::Result<String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let token = token.as_raw_handle();
    let mut bytes = 0;
    unsafe { GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut bytes) };
    if bytes == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut storage = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            storage.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let user = unsafe { &*storage.as_ptr().cast::<TOKEN_USER>() };
    let mut raw = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut raw) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let value = Local(raw.cast());
    let length = (0..).take_while(|&i| unsafe { *raw.add(i) != 0 }).count();
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(raw, length) });
    drop(value);
    Ok(text)
}

fn name(sid: &str) -> String {
    format!(r"\\.\pipe\Rumby-{sid}")
}

pub(super) struct Endpoint {
    sid: String,
    name: String,
    server: NamedPipeServer,
}

impl Endpoint {
    pub fn bind() -> Result<Self> {
        let sid = current_sid()?;
        let name = name(&sid);
        let server = Self::create(&sid, &name, true)?;
        Ok(Self { sid, name, server })
    }

    fn create(sid: &str, name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let acl = wide(&format!("D:P(A;;GA;;;{sid})"));
        let mut descriptor = ptr::null_mut();
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                acl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let descriptor = Local(descriptor);
        let mut security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        // The pipe admits connections from this Windows account only and refuses network clients.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    name,
                    (&mut security as *mut SECURITY_ATTRIBUTES).cast(),
                )
        }
    }

    pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
        self.server.connect().await?;
        let next = Self::create(&self.sid, &self.name, false)?;
        Ok(std::mem::replace(&mut self.server, next))
    }
}

pub(super) async fn relay(frame: &[u8], reply: &mut Vec<u8>) -> Result<()> {
    let name = name(&current_sid()?);
    let mut stream = timeout(Duration::from_secs(5), async {
        loop {
            match ClientOptions::new().open(&name) {
                Ok(pipe) => return Ok(pipe),
                Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
                Err(error) => return Err(connection_error(error)),
            }
        }
    })
    .await??;
    timeout(Duration::from_secs(5), stream.write_all(frame)).await??;
    let result = timeout(
        TOOL_TIMEOUT + Duration::from_secs(10),
        tokio::io::BufReader::new(stream)
            .take(16 * 1024 * 1024)
            .read_until(b'\n', reply),
    )
    .await?;
    match result {
        Ok(_) => Ok(()),
        Err(error) if error.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
