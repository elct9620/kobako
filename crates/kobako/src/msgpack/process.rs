//! The exit status position: a process's status read back as a number.

use super::Value;

use crate::sandbox::ExitStatus;
use crate::Error;

impl ExitStatus {
    /// The status the script ended with, as `std::process::ExitStatus::code`
    /// answers it: 0 at its end, the status its `exit` or `exit!` gives, 1
    /// for an exception escaping it or a wrong argument, 2 for no program.
    /// `None` for a run that trapped, panicked, or was killed, which ended
    /// with no status of its own.
    pub fn code(&self) -> Option<i32> {
        match self.execution().value() {
            Ok(Value::Int(code)) => i32::try_from(code).ok(),
            Ok(Value::UInt(code)) => i32::try_from(code).ok(),
            Err(Error::Exit(code)) => Some(code),
            _ => None,
        }
    }

    /// Whether the script ended with status 0.
    pub fn success(&self) -> bool {
        self.code() == Some(0)
    }
}
