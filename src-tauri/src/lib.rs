pub mod assistant;
mod desktop;
mod files;
mod imports;
mod legacy;
mod management;
#[cfg(target_os = "android")]
mod mobile;
mod nutrition;
mod reminders;
pub mod secrets;
mod storage;
mod summary;
pub mod sync;
pub mod tools;
mod trends;
mod validate;
use serde_json::{json, Value};
pub use storage::{Database, Res};
pub fn default_target() -> Value {
    json!({"kind":"target","id":"default","rev":0,"date":"1900-01-01","phase":"均衡减脂","kcal":2750,"protein":220,"fat":90,"carbs":265,"pMin":200,"pMax":230,"fMin":75,"fMax":100,"weekly":19250})
}
