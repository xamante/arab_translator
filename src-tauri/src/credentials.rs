//! El APP_TOKEN del servidor, guardado en el Administrador de credenciales de
//! Windows (entrada genérica «arab_translator/app_token»), no en un archivo.

const TARGET: &str = "arab_translator/app_token";

#[cfg(windows)]
mod imp {
    use super::TARGET;
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn save(token: &str) -> Result<(), String> {
        let mut target = wide(TARGET);
        let mut user = wide("arab_translator");
        let mut blob = token.as_bytes().to_vec();
        // SAFETY: CREDENTIALW es un struct C plano; los punteros apuntan a
        // buffers que viven hasta después de CredWriteW.
        unsafe {
            let mut cred: CREDENTIALW = std::mem::zeroed();
            cred.Type = CRED_TYPE_GENERIC;
            cred.TargetName = target.as_mut_ptr();
            cred.UserName = user.as_mut_ptr();
            cred.CredentialBlobSize = blob.len() as u32;
            cred.CredentialBlob = blob.as_mut_ptr();
            cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
            if CredWriteW(&cred, 0) == 0 {
                return Err("No se pudo guardar el token en el Administrador de credenciales".into());
            }
        }
        Ok(())
    }

    pub fn load() -> Option<String> {
        let target = wide(TARGET);
        // SAFETY: CredReadW rellena `pcred` con memoria que liberamos con CredFree.
        unsafe {
            let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();
            if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pcred) == 0 || pcred.is_null() {
                return None;
            }
            let c = &*pcred;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let token = String::from_utf8(bytes.to_vec()).ok();
            CredFree(pcred as *const _);
            token.filter(|t| !t.is_empty())
        }
    }
}

/// Fuera de Windows (solo para desarrollo): variable de entorno APP_TOKEN.
#[cfg(not(windows))]
mod imp {
    pub fn save(_token: &str) -> Result<(), String> {
        let _ = super::TARGET;
        Err("Fuera de Windows, define la variable de entorno APP_TOKEN".into())
    }

    pub fn load() -> Option<String> {
        std::env::var("APP_TOKEN").ok().filter(|t| !t.is_empty())
    }
}

pub fn save_token(token: &str) -> Result<(), String> {
    imp::save(token)
}

pub fn load_token() -> Option<String> {
    imp::load()
}
