//! SenkuDB interactive terminal: rustyline REPL, comfy-table output, SQL
//! scripts, CSV export, timing and relational-theory commands.

use anyhow::{anyhow, Context, Result};
use comfy_table::presets::UTF8_FULL;
use comfy_table::{ContentArrangement, Table};
use rustyline::error::ReadlineError;
use rustyline::DefaultEditor;
use senkudb_core::executor::{Database, QueryResult};
use senkudb_core::theory::{self, AttrSet, Fd};
use senkudb_core::value::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args = match Args::parse(std::env::args().skip(1).collect()) {
        Ok(Some(args)) => args,
        Ok(None) => return,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(2);
        }
    };
    if let Err(err) = run(args) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

struct Args {
    db_path: PathBuf,
    ephemeral: bool,
    execute: Vec<String>,
    scripts: Vec<String>,
    csv: Option<PathBuf>,
    timing: bool,
    user: Option<String>,
    password: Option<String>,
    interactive: bool,
}

impl Args {
    fn parse(argv: Vec<String>) -> Result<Option<Args>> {
        let mut args = Args {
            db_path: PathBuf::from("senkudb.db"),
            ephemeral: false,
            execute: Vec::new(),
            scripts: Vec::new(),
            csv: None,
            timing: false,
            user: None,
            password: None,
            interactive: false,
        };
        let mut i = 0;
        while i < argv.len() {
            let arg = &argv[i];
            match arg.as_str() {
                "-h" | "--help" => {
                    print_help();
                    return Ok(None);
                }
                "-V" | "--version" => {
                    println!("senkudb {VERSION}");
                    return Ok(None);
                }
                "--db" => {
                    i += 1;
                    args.db_path =
                        PathBuf::from(argv.get(i).ok_or_else(|| anyhow!("--db needs a path"))?);
                }
                "--ephemeral" | "--memory" => args.ephemeral = true,
                "-e" | "--execute" => {
                    i += 1;
                    args.execute.push(
                        argv.get(i)
                            .ok_or_else(|| anyhow!("--execute needs SQL"))?
                            .clone(),
                    );
                }
                "-f" | "--file" => {
                    i += 1;
                    args.scripts.push(
                        argv.get(i)
                            .ok_or_else(|| anyhow!("--file needs a path"))?
                            .clone(),
                    );
                }
                "--csv" => {
                    i += 1;
                    args.csv = Some(PathBuf::from(
                        argv.get(i).ok_or_else(|| anyhow!("--csv needs a path"))?,
                    ));
                }
                "--timing" => args.timing = true,
                "--user" => {
                    i += 1;
                    args.user = Some(
                        argv.get(i)
                            .ok_or_else(|| anyhow!("--user needs a name"))?
                            .clone(),
                    );
                }
                "--password" => {
                    i += 1;
                    args.password = Some(
                        argv.get(i)
                            .ok_or_else(|| anyhow!("--password needs a value"))?
                            .clone(),
                    );
                }
                "-i" | "--interactive" => args.interactive = true,
                other if other.starts_with('-') => {
                    return Err(anyhow!("unknown option '{other}'"));
                }
                other => args.scripts.push(other.to_string()),
            }
            i += 1;
        }
        Ok(Some(args))
    }
}

fn print_help() {
    println!(
        "senkudb {VERSION} - a small relational database\n\n\
         Usage: senkudb [options] [script.sql ...]\n\n\
         Options:\n  \
           --db <path>         database file (default senkudb.db)\n  \
           --ephemeral         in-memory-style throw-away database\n  \
           -e, --execute <sql> execute SQL or relational algebra and exit\n  \
           -f, --file <path>   execute a .sql script\n  \
           --csv <path>        export the last result set to CSV\n  \
           --timing            print execution time per statement\n  \
           --user <name>       log in as a catalog user\n  \
           --password <value>  password for --user\n  \
           -i, --interactive   open the REPL after scripts\n  \
           -h, --help          show this help\n  \
           -V, --version       show the version\n\n\
         REPL commands:\n  \
           .help  .tables  .databases  .use <db>  .views  .describe <table>  SOURCE <file>  .csv <file>\n  \
           .timing on|off  .login <user> <password>  .theory <keys|closure|normalize> ...\n  \
           .quit"
    );
}

fn run(args: Args) -> Result<()> {
    let mut session = Session::open(&args)?;

    let mut ok = true;
    for sql in &args.execute {
        ok &= session.run_text(sql)?;
    }
    for script in &args.scripts {
        ok &= session.run_file(Path::new(script))?;
    }
    if let Some(path) = &args.csv {
        if let Some((columns, rows)) = &session.last_rows {
            write_csv(path, columns, rows)?;
            println!("exported {} row(s) to {}", rows.len(), path.display());
        } else if ok {
            return Err(anyhow!("--csv: the last statement returned no rows"));
        }
    }
    if !ok {
        std::process::exit(1);
    }
    if args.interactive || (args.execute.is_empty() && args.scripts.is_empty()) {
        session.repl()?;
    }
    Ok(())
}

struct Session {
    db: Database,
    timing: bool,
    last_rows: Option<(Vec<String>, Vec<Vec<Value>>)>,
    history_path: Option<PathBuf>,
}

impl Session {
    fn open(args: &Args) -> Result<Session> {
        let db = if args.ephemeral {
            Database::ephemeral()
        } else {
            Database::open(&args.db_path)
                .with_context(|| format!("opening database {}", args.db_path.display()))?
        };
        let mut session = Session {
            db,
            timing: args.timing,
            last_rows: None,
            history_path: std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|home| PathBuf::from(home).join(".senkudb_history")),
        };
        if let Some(user) = &args.user {
            let password = args.password.clone().unwrap_or_default();
            session.db.login(user, &password)?;
            println!("logged in as {user}");
        }
        Ok(session)
    }

    fn run_text(&mut self, text: &str) -> Result<bool> {
        let trimmed = text.trim();
        if trimmed.starts_with('.') {
            self.meta_command(trimmed);
            return Ok(true);
        }
        let mut ok = true;
        for statement in split_statements(text) {
            if !self.execute_statement(&statement) {
                ok = false;
            }
        }
        Ok(ok)
    }

    fn run_file(&mut self, path: &Path) -> Result<bool> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("reading script {}", path.display()))?;
        // Windows editors often save UTF-8 with a byte-order mark; strip it
        // before the parser sees the first statement.
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let mut ok = true;
        for statement in split_statements(&text) {
            if !self.execute_statement(&statement) {
                ok = false;
            }
        }
        Ok(ok)
    }

    /// Execute one statement (SQL or relational algebra), print the result and
    /// return whether it succeeded.
    fn execute_statement(&mut self, sql: &str) -> bool {
        if sql.trim().is_empty() {
            return true;
        }
        let started = Instant::now();
        match self.db.execute(sql) {
            Ok(results) => {
                for result in &results {
                    self.print_result(result);
                }
                if self.timing {
                    println!("Time: {}", format_duration(started.elapsed()));
                }
                true
            }
            Err(err) => {
                println!("error: {err}");
                false
            }
        }
    }

    fn print_result(&mut self, result: &QueryResult) {
        match result {
            QueryResult::Rows {
                columns,
                rows,
                message,
            } => {
                self.last_rows = Some((columns.clone(), rows.clone()));
                if rows.is_empty() {
                    println!("{message}");
                    return;
                }
                let mut table = Table::new();
                table
                    .load_preset(UTF8_FULL)
                    .set_content_arrangement(ContentArrangement::Dynamic)
                    .set_header(columns);
                for row in rows {
                    table.add_row(row.iter().map(Value::to_string));
                }
                println!("{table}");
                println!("{message}");
            }
            QueryResult::Command { message, .. } => {
                println!("{message}");
            }
        }
    }

    fn repl(&mut self) -> Result<()> {
        let mut editor = DefaultEditor::new()?;
        if let Some(path) = &self.history_path {
            let _ = editor.load_history(path);
        }
        println!("SenkuDB {VERSION} - type .help for commands, .quit to exit.");
        let mut buffer = String::new();
        loop {
            let prompt = if buffer.is_empty() {
                format!("{}> ", self.db.database_name())
            } else {
                "      -> ".to_string()
            };
            match editor.readline(&prompt) {
                Ok(line) => {
                    let trimmed = line.trim();
                    if buffer.is_empty() && trimmed.starts_with('.') {
                        if !self.meta_command(trimmed) {
                            break;
                        }
                        let _ = editor.add_history_entry(trimmed);
                        continue;
                    }
                    if buffer.is_empty() {
                        let lower = trimmed.to_ascii_lowercase();
                        if lower == "source" || lower.starts_with("source ") {
                            let path = trimmed["source".len()..].trim();
                            if path.is_empty() {
                                println!("usage: SOURCE <file.sql>");
                            } else if let Err(err) = self.run_file(Path::new(path)) {
                                println!("error: {err:#}");
                            }
                            let _ = editor.add_history_entry(trimmed);
                            continue;
                        }
                    }
                    if buffer.is_empty() && trimmed.is_empty() {
                        continue;
                    }
                    if !trimmed.is_empty() {
                        let _ = editor.add_history_entry(trimmed);
                    }
                    if buffer.is_empty()
                        && (senkudb_core::executor::ra::looks_like_ra(trimmed)
                            || trimmed.starts_with("SELECT[")
                            || trimmed.starts_with("PROJECT["))
                    {
                        self.execute_statement(trimmed);
                        buffer.clear();
                        continue;
                    }
                    if trimmed.is_empty() {
                        if !buffer.trim().is_empty() {
                            self.execute_statement(&buffer);
                        }
                        buffer.clear();
                        continue;
                    }
                    buffer.push_str(trimmed);
                    buffer.push('\n');
                    if statement_end(&buffer) {
                        let sql = std::mem::take(&mut buffer);
                        self.execute_statement(&sql);
                    }
                }
                Err(ReadlineError::Interrupted) => {
                    buffer.clear();
                    println!("^C");
                }
                Err(ReadlineError::Eof) => break,
                Err(err) => return Err(err.into()),
            }
        }
        if let Some(path) = &self.history_path {
            let _ = editor.save_history(path);
        }
        Ok(())
    }

    /// Handle a dot command; returns false to leave the REPL.
    fn meta_command(&mut self, line: &str) -> bool {
        let (command, rest) = match line.split_once(char::is_whitespace) {
            Some((c, r)) => (c, r.trim()),
            None => (line, ""),
        };
        match command {
            ".quit" | ".exit" | ".q" => return false,
            ".help" | ".h" => print_help(),
            ".tables" => {
                let _ = self.run_text("SHOW TABLES");
            }
            ".databases" => {
                let _ = self.run_text("SHOW DATABASES");
            }
            ".use" => {
                if rest.is_empty() {
                    println!("usage: .use <database>");
                } else {
                    let _ = self.run_text(&format!("USE {rest}"));
                }
            }
            ".views" => {
                let _ = self.run_text("SHOW VIEWS");
            }
            ".describe" | ".desc" => {
                if rest.is_empty() {
                    println!("usage: .describe <table>");
                } else {
                    let _ = self.run_text(&format!("DESCRIBE {rest}"));
                }
            }
            ".read" | ".source" => {
                if rest.is_empty() {
                    println!("usage: .read <file.sql> (also SOURCE <file.sql>)");
                } else if let Err(err) = self.run_file(Path::new(rest)) {
                    println!("error: {err:#}");
                }
            }
            ".csv" => {
                if rest.is_empty() {
                    println!("usage: .csv <file.csv>");
                } else {
                    match &self.last_rows {
                        Some((columns, rows)) => {
                            if let Err(err) = write_csv(Path::new(rest), columns, rows) {
                                println!("error: {err:#}");
                            } else {
                                println!("exported {} row(s) to {rest}", rows.len());
                            }
                        }
                        None => println!("no result set to export"),
                    }
                }
            }
            ".timing" => match rest.to_ascii_lowercase().as_str() {
                "on" | "" => {
                    self.timing = true;
                    println!("timing on");
                }
                "off" => {
                    self.timing = false;
                    println!("timing off");
                }
                other => println!("usage: .timing on|off (got '{other}')"),
            },
            ".login" => {
                let mut parts = rest.split_whitespace();
                match (parts.next(), parts.next()) {
                    (Some(user), Some(password)) => match self.db.login(user, password) {
                        Ok(()) => println!("logged in as {user}"),
                        Err(err) => println!("error: {err}"),
                    },
                    _ => println!("usage: .login <user> <password>"),
                }
            }
            ".theory" => self.theory_command(rest),
            other => println!("unknown command '{other}'. Type .help."),
        }
        true
    }

    fn theory_command(&mut self, rest: &str) {
        let (sub, payload) = match rest.split_once(char::is_whitespace) {
            Some((s, p)) => (s, p.trim()),
            None => (rest, ""),
        };
        let parsed = parse_theory(payload);
        let (attributes, fds) = match parsed {
            Ok(parts) => parts,
            Err(err) => {
                println!("error: {err}");
                return;
            }
        };
        match sub {
            "keys" | "candidate" => {
                let keys = theory::candidate_keys(&attributes, &fds);
                println!("candidate keys:");
                for key in keys {
                    println!("  {}", theory::set_text(&key));
                }
            }
            "closure" | "close" => {
                let left = attributes.clone();
                let closed = theory::closure(&left, &fds);
                println!(
                    "{} + = {}",
                    theory::set_text(&left),
                    theory::set_text(&closed)
                );
            }
            "cover" | "minimal" => {
                println!("canonical cover:");
                for fd in theory::canonical_cover(&fds) {
                    println!("  {fd}");
                }
            }
            "normalize" | "normal" | "nf" => {
                let all = attributes.clone();
                let keys = theory::candidate_keys(&all, &fds);
                println!("attributes: {}", theory::set_text(&all));
                println!("candidate keys:");
                for key in &keys {
                    println!("  {}", theory::set_text(key));
                }
                println!("canonical cover:");
                for fd in theory::canonical_cover(&fds) {
                    println!("  {fd}");
                }
                println!("normal form: {}", theory::normal_form(&all, &fds));
                let third = theory::decompose_3nf("R", &all, &fds);
                println!("3NF decomposition:");
                for schema in &third {
                    println!("  {schema}");
                }
                println!(
                    "  3NF lossless: {}, dependency preserving: {}",
                    theory::is_lossless_join(&third, &all, &fds),
                    theory::preserves_dependencies(&third, &fds)
                );
                let bcnf = theory::decompose_bcnf("R", &all, &fds);
                println!("BCNF decomposition:");
                for schema in &bcnf {
                    println!("  {schema}");
                }
                println!(
                    "  BCNF lossless: {}, dependency preserving: {}",
                    theory::is_lossless_join(&bcnf, &all, &fds),
                    theory::preserves_dependencies(&bcnf, &fds)
                );
            }
            other => {
                println!("unknown theory command '{other}'. Use keys, closure, cover or normalize.")
            }
        }
    }
}

fn parse_theory(payload: &str) -> Result<(AttrSet, Vec<Fd>)> {
    let (attr_text, fd_text) = payload
        .split_once(';')
        .ok_or_else(|| anyhow!("expected '<attributes> ; <fds>', e.g. 'A B C ; A->B, B->C'"))?;
    let attributes: AttrSet = attr_text
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase())
        .collect();
    if attributes.is_empty() {
        return Err(anyhow!("no attributes given"));
    }
    let mut fds = Vec::new();
    for item in fd_text.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let (lhs, rhs) = item
            .split_once("->")
            .ok_or_else(|| anyhow!("functional dependency '{item}' needs '->'"))?;
        let lhs: AttrSet = split_attrs(lhs, &attributes);
        let rhs: AttrSet = split_attrs(rhs, &attributes);
        if rhs.is_empty() {
            return Err(anyhow!(
                "functional dependency '{item}' has an empty right side"
            ));
        }
        fds.push(Fd::from_sets(lhs, rhs));
    }
    theory::validate_fds(&attributes, &fds)?;
    Ok((attributes, fds))
}

/// Split an attribute list such as `A B` or `AB` into known attributes.
fn split_attrs(text: &str, attributes: &AttrSet) -> AttrSet {
    let mut out = AttrSet::new();
    for token in text
        .split(|c: char| c == ',' || c == '+' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase())
    {
        if attributes.contains(&token) {
            out.insert(token);
        } else {
            let chars: Vec<String> = token
                .chars()
                .map(|c| c.to_string())
                .filter(|c| attributes.contains(c))
                .collect();
            if !chars.is_empty() && chars.len() == token.chars().count() {
                out.extend(chars);
            } else {
                out.insert(token);
            }
        }
    }
    out
}

fn write_csv(path: &Path, columns: &[String], rows: &[Vec<Value>]) -> Result<()> {
    let mut writer =
        csv::Writer::from_path(path).with_context(|| format!("creating CSV {}", path.display()))?;
    writer.write_record(columns)?;
    for row in rows {
        let record: Vec<String> = row
            .iter()
            .map(|v| {
                if v.is_null() {
                    String::new()
                } else {
                    v.to_string()
                }
            })
            .collect();
        writer.write_record(record)?;
    }
    writer.flush()?;
    Ok(())
}

fn format_duration(duration: Duration) -> String {
    let micros = duration.as_secs_f64() * 1_000_000.0;
    if micros >= 1_000_000.0 {
        format!("{:.3} s", micros / 1_000_000.0)
    } else if micros >= 1_000.0 {
        format!("{:.3} ms", micros / 1_000.0)
    } else {
        format!("{micros:.1} us")
    }
}

/// Split a script on statement terminators, respecting quotes and comments.
fn split_statements(script: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut chars = script.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            current.push(c);
            if c == q {
                // Doubled quotes stay inside the string.
                if chars.peek() == Some(&q) {
                    current.push(chars.next().unwrap());
                } else {
                    quote = None;
                }
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                current.push(c);
            }
            '-' if chars.peek() == Some(&'-') => {
                while let Some(next) = chars.next() {
                    if next == '\n' {
                        break;
                    }
                }
                current.push('\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '*' && chars.peek() == Some(&'/') {
                        chars.next();
                        break;
                    }
                }
            }
            ';' => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    statements.push(trimmed.to_string());
                }
                current.clear();
            }
            _ => current.push(c),
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        statements.push(trimmed.to_string());
    }
    statements
}

/// True when the buffered input ends with a top-level statement terminator.
fn statement_end(buffer: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut last_significant = None;
    for c in buffer.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            c if !c.is_whitespace() => last_significant = Some(c),
            _ => {}
        }
    }
    quote.is_none() && last_significant == Some(';')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_scripts_on_semicolons() {
        let parts = split_statements("SELECT 1; SELECT ';'; -- hi\nSELECT 3;");
        assert_eq!(parts.len(), 3);
        assert!(parts[1].contains("';'"));
    }

    #[test]
    fn detects_statement_end() {
        assert!(statement_end("SELECT 1;"));
        assert!(!statement_end("SELECT ';'"));
        assert!(!statement_end("SELECT 1"));
    }

    #[test]
    fn parses_theory_payload() {
        let (attrs, fds) = parse_theory("A B C ; A->B, B->C").unwrap();
        assert_eq!(attrs.len(), 3);
        assert_eq!(fds.len(), 2);
    }
}
