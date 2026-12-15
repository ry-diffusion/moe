//! The macOS prompt (Touch ID or the account password) that must pass before Moe opens its network listener (card #546, ADR 0064).
//!
//! The native call is one small function, [`NativeAuth::confirm`], behind the daemon's `LocalAuth` trait; tests use a fake. What the
//! system answered is turned into a [`LocalAuthResult`] by [`classify`], which is pure and tested. No new crate: `objc2` and `block2` are
//! already dependencies, and `LAContext` is bound by hand (one class, one method) instead of pulling `objc2-local-authentication`.

use moe_daemon::remote::{LocalAuth, LocalAuthResult};

/// `LAError` codes that mean "the person said no" (user cancel, system cancel, app cancel), not "it could not run".
#[cfg(any(target_os = "macos", test))] // only the macOS prompt reads the system's answer
const CANCEL_CODES: [i64; 3] = [-2, -4, -9];

/// What the system said: `success`, and when it did not succeed the `NSError` code and text.
#[cfg(any(target_os = "macos", test))]
pub fn classify(success: bool, error: Option<(i64, String)>) -> LocalAuthResult {
    match (success, error) {
        (true, _) => LocalAuthResult::Approved,
        (false, Some((code, _))) if CANCEL_CODES.contains(&code) => LocalAuthResult::Cancelled,
        (false, Some((code, why))) => LocalAuthResult::Failed(format!("{why} (code {code})")),
        (false, None) => LocalAuthResult::Failed("the system gave no reason".into()),
    }
}

/// The real prompt. On a platform without one it fails closed.
pub struct NativeAuth;

impl LocalAuth for NativeAuth {
    fn confirm(&self, reason: &str) -> LocalAuthResult {
        native::confirm(reason)
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod native {
    use std::sync::mpsc;
    use std::time::Duration;

    use block2::RcBlock;
    use moe_daemon::remote::LocalAuthResult;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{msg_send, MainThreadMarker};
    use objc2_foundation::{NSError, NSString};

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    /// `LAPolicyDeviceOwnerAuthentication`: biometrics, falling back to the account password.
    const POLICY_OWNER_AUTH: isize = 2;
    /// Nobody answers for ever: past this the attempt counts as a failure and nothing is turned on.
    const WAIT: Duration = Duration::from_secs(120);

    pub fn confirm(reason: &str) -> LocalAuthResult {
        // The prompt is shown by the system; it can be asked from any thread, but not from a thread that must keep painting.
        if MainThreadMarker::new().is_some() {
            tracing::error!("local authentication was asked on the main thread; refused");
            return LocalAuthResult::Failed("the prompt must not run on the UI thread".into());
        }
        let Some(class) = AnyClass::get(c"LAContext") else {
            tracing::warn!("LAContext is not available");
            return LocalAuthResult::Failed("LocalAuthentication is not available".into());
        };
        let (tx, rx) = mpsc::channel::<(bool, Option<(i64, String)>)>();
        let reply = RcBlock::new(move |ok: Bool, err: *mut NSError| {
            let error = unsafe { err.as_ref() }.map(|e| (i64::try_from(e.code()).unwrap_or(0), e.localizedDescription().to_string()));
            let _ = tx.send((ok.as_bool(), error));
        });
        let reason = NSString::from_str(reason);
        // SAFETY: `LAContext` is a plain Objective-C class; `init`, `evaluatePolicy:localizedReason:reply:` have these signatures, and the
        // reply block (copied by the call) only owns a channel sender.
        unsafe {
            let ctx: Retained<AnyObject> = msg_send![msg_send![class, alloc], init];
            let _: () = msg_send![&*ctx, evaluatePolicy: POLICY_OWNER_AUTH, localizedReason: &*reason, reply: &*reply];
            if let Ok((ok, err)) = rx.recv_timeout(WAIT) {
                tracing::info!(approved = ok, "local authentication answered");
                super::classify(ok, err)
            } else {
                let _: () = msg_send![&*ctx, invalidate];
                tracing::warn!("local authentication timed out");
                LocalAuthResult::Failed("timed out".into())
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use moe_daemon::remote::LocalAuthResult;

    pub fn confirm(_: &str) -> LocalAuthResult {
        LocalAuthResult::Failed("local authentication is only implemented on macOS".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_systems_answer_maps_to_one_of_three_results() {
        assert_eq!(classify(true, None), LocalAuthResult::Approved);
        assert_eq!(classify(false, Some((-2, "User Cancel".into()))), LocalAuthResult::Cancelled);
        assert_eq!(classify(false, Some((-9, "App Cancel".into()))), LocalAuthResult::Cancelled);
        assert!(matches!(classify(false, Some((-5, "no passcode".into()))), LocalAuthResult::Failed(w) if w.contains("no passcode")));
        assert!(matches!(classify(false, None), LocalAuthResult::Failed(_)));
        // A success flag wins over a stray error object.
        assert_eq!(classify(true, Some((-2, "x".into()))), LocalAuthResult::Approved);
    }
}
