//! "Start with Windows" via the current user's Run key.

use std::io;

use crate::win::{delete_hkcu_value, read_hkcu_string, write_hkcu_string};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "replay-guard";

pub fn is_enabled() -> bool {
    read_hkcu_string(RUN_KEY, VALUE_NAME).is_some()
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    if enabled {
        let exe = std::env::current_exe()?;
        write_hkcu_string(RUN_KEY, VALUE_NAME, &format!("\"{}\"", exe.display()))
    } else {
        delete_hkcu_value(RUN_KEY, VALUE_NAME)
    }
}
