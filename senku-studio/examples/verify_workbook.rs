//! Verify the practical workbook from the terminal.
//!
//! Every SQL task of the fourteen labs is executed against a throw-away
//! database; the tool prints one line per task and fails when a task does not
//! behave as the workbook promises.
//!
//! Run with `cargo run -p senku-studio --example verify_workbook`.

use senku_studio::session::Session;
use senku_studio::workbook::{self, TaskKind};
use senku_studio::LaunchOptions;

fn main() {
    let dir = std::env::temp_dir().join(format!("senku-workbook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    let options = LaunchOptions {
        db_path: dir.join("workbook.db"),
        ephemeral: false,
    };
    let (mut session, warning) = Session::bootstrap(&options);
    assert!(warning.is_none(), "{:?}", warning);

    let mut checked = 0usize;
    let mut failed = 0usize;
    for lab in workbook::labs() {
        println!("Lab {:02} · {}", lab.number, lab.title);
        for (index, task) in lab.tasks.iter().enumerate() {
            if task.kind != TaskKind::Sql {
                println!("  {:>2}  tool  {}", index + 1, task.title);
                continue;
            }
            checked += 1;
            let outcome = match task.run_as {
                Some(user) => session.execute_as(user, user, task.sql),
                None => session.execute(task.sql),
            };
            let ok = match (&outcome, task.expect_error) {
                (Ok(_), false) => true,
                (Ok(_), true) => false,
                (Err(_), true) => true,
                (Err(_), false) => false,
            };
            if ok {
                println!("  {:>2}  ok    {}", index + 1, task.title);
            } else {
                failed += 1;
                let reason = match &outcome {
                    Ok(_) => "succeeded but should have been rejected".to_string(),
                    Err(err) => err.to_string(),
                };
                println!("  {:>2}  FAIL  {} ({reason})", index + 1, task.title);
            }
        }
    }
    std::fs::remove_dir_all(&dir).ok();
    println!("\n{checked} statement(s) checked, {failed} failure(s)");
    if failed > 0 {
        std::process::exit(1);
    }
}
