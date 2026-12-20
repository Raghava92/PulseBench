//! Test helper: writes saved settings into a benchmark profile's database,
//! so a contender starts with them (screenshot checks of stage 5).
//!
//! `cargo run -p pulsebench-core --example set_setting -- <db> <key>=<value>...`

use pulsebench_core::Store;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(db) = args.next() else {
        eprintln!("usage: set_setting <db> <key>=<value>...");
        return ExitCode::from(2);
    };
    let store = match Store::open(std::path::Path::new(&db)) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("cannot open {db}: {error}");
            return ExitCode::FAILURE;
        }
    };
    for pair in args {
        let Some((key, value)) = pair.split_once('=') else {
            eprintln!("not key=value: {pair}");
            return ExitCode::from(2);
        };
        if let Err(error) = store.set_setting(key, value) {
            eprintln!("cannot set {key}: {error}");
            return ExitCode::FAILURE;
        }
        println!("{key} = {value}");
    }
    ExitCode::SUCCESS
}
