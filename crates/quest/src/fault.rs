//! One simulated failure per process, including across Activity recreation.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy)]
pub(crate) enum Step {
    Swapchain = 1,
    Submit,
}

pub(crate) struct Fault(AtomicU8);

impl Fault {
    fn parse(value: &[u8]) -> Self {
        Self(AtomicU8::new(match value {
            b"swapchain" => Step::Swapchain as u8,
            b"submit" => Step::Submit as u8,
            _ => 0,
        }))
    }

    pub(crate) fn check(&self, step: Step) -> Result<(), String> {
        // Keep the normal frame path read-only.
        let expected = step as u8;
        if self.0.load(Ordering::Relaxed) == expected
            && self.0.swap(0, Ordering::Relaxed) == expected
        {
            let name = match step {
                Step::Swapchain => "swapchain",
                Step::Submit => "submit",
            };
            return Err(format!("injected {name} failure (debug.pulsefire.fail)"));
        }
        Ok(())
    }
}

#[cfg(all(target_os = "android", feature = "fault-injection"))]
pub(crate) fn configured() -> &'static Fault {
    use std::sync::OnceLock;
    static FAULT: OnceLock<Fault> = OnceLock::new();
    FAULT.get_or_init(|| {
        extern "C" {
            fn __system_property_get(name: *const libc::c_char, value: *mut libc::c_char) -> libc::c_int;
        }
        // Bionic writes at most PROP_VALUE_MAX (92) bytes including the NUL.
        let mut value = [0u8; 92];
        let len = unsafe {
            __system_property_get(c"debug.pulsefire.fail".as_ptr(), value.as_mut_ptr().cast())
        };
        Fault::parse(&value[..len as usize])
    })
}

#[cfg(test)]
mod tests {
    use super::{Fault, Step::*};

    #[test]
    fn only_exact_names_arm_a_failure() {
        for value in ["", "off", "Submit", "submit ", "swap", "swapchain2"] {
            let fault = Fault::parse(value.as_bytes());
            fault.check(Swapchain).unwrap();
            fault.check(Submit).unwrap();
        }
    }

    #[test]
    fn only_matching_step_consumes_the_fault_once() {
        for (name, target, other) in [
            ("swapchain", Swapchain, Submit),
            ("submit", Submit, Swapchain),
        ] {
            let fault = Fault::parse(name.as_bytes());
            fault.check(other).unwrap();
            assert!(fault.check(target).unwrap_err().contains(name));
            fault.check(target).unwrap();
            fault.check(other).unwrap();
        }
    }
}
