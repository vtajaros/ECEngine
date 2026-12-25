pub mod decks;
pub mod gauntlet;
pub mod io;
pub mod progress;

use serde_json::{json, Value};

pub fn ok_empty() -> Value {
    json!({ "success": true })
}

pub fn ok_data<T: serde::Serialize>(data: T) -> Value {
    json!({ "success": true, "data": data })
}

pub fn err_msg(e: impl std::fmt::Display) -> Value {
    json!({ "success": false, "error": e.to_string() })
}

pub fn wrap_data<T: serde::Serialize>(res: ecengine_core::Result<T>) -> Value {
    match res {
        Ok(d) => ok_data(d),
        Err(e) => err_msg(e),
    }
}

pub fn wrap_unit(res: ecengine_core::Result<()>) -> Value {
    match res {
        Ok(()) => ok_empty(),
        Err(e) => err_msg(e),
    }
}
