// The server console, a line editor with tab completion on a terminal, plain lines under panels.

use crossbeam::queue::SegQueue;
use rustyline::completion::Completer;
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::DefaultHistory;
use rustyline::validate::Validator;
use rustyline::{CompletionType, Config, Context, Editor, ExternalPrinter, Helper};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

/// A completion request of the console, answered by the game in the main window.
pub(crate) struct Completion {
    /// The line up to the cursor.
    pub line: String,
    /// Receives where the replaced text starts and the candidates.
    pub reply: mpsc::Sender<(usize, Vec<String>)>,
}

/// Completion requests waiting for the main window.
pub(crate) type CompletionQueue = Arc<SegQueue<Completion>>;

/// How long the editor waits for the game to answer a completion.
const COMPLETION_WAIT: Duration = Duration::from_secs(2);

/// Asks the game for completions of a line, nothing when it does not answer in time.
pub(crate) fn ask(queue: &SegQueue<Completion>, line: &str) -> (usize, Vec<String>) {
    let (reply, rx) = mpsc::channel();
    queue.push(Completion {
        line: line.to_owned(),
        reply,
    });
    rx.recv_timeout(COMPLETION_WAIT)
        .unwrap_or((line.len(), Vec::new()))
}

/// The line editor helper that completes commands like the vanilla command suggestions.
struct ConsoleHelper {
    queue: CompletionQueue,
}

impl Completer for ConsoleHelper {
    type Candidate = String;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<String>)> {
        let (start, list) = ask(&self.queue, &line[..pos]);
        Ok((start.min(pos), list))
    }
}

impl Hinter for ConsoleHelper {
    type Hint = String;
}

impl Highlighter for ConsoleHelper {}

impl Validator for ConsoleHelper {}

impl Helper for ConsoleHelper {}

/// Reads console lines on a background thread and queues them as commands.
pub(crate) fn start(lines: Arc<SegQueue<String>>, completions: CompletionQueue) {
    let _ = std::thread::Builder::new()
        .name("Server console handler".into())
        .spawn(move || {
            use std::io::IsTerminal;
            let tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
            let editor = tty && !plain_terminal(|k| std::env::var(k).ok());
            if !(editor && interactive(&lines, completions)) {
                plain(&lines);
            }
        });
}

// Whether a terminal is shown line by line. Hosting panels set P_SERVER_UUID.
fn plain_terminal(var: impl Fn(&str) -> Option<String>) -> bool {
    var("P_SERVER_UUID").is_some() || var("TERM").as_deref() == Some("dumb")
}

// Plain lines from stdin, like the vanilla console thread.
fn plain(lines: &SegQueue<String>) {
    let mut line = String::new();
    loop {
        line.clear();
        match std::io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => lines.push(line.trim().to_owned()),
        }
    }
}

// The line editor, false when the terminal cannot run it.
fn interactive(lines: &SegQueue<String>, completions: CompletionQueue) -> bool {
    let config = Config::builder()
        .completion_type(CompletionType::List)
        .auto_add_history(false)
        .build();
    let Ok(mut editor) = Editor::<ConsoleHelper, DefaultHistory>::with_config(config) else {
        return false;
    };
    editor.set_helper(Some(ConsoleHelper { queue: completions }));
    // Log lines print above the prompt instead of through it.
    if let Ok(mut printer) = editor.create_external_printer() {
        crate::logs::set_console_sink(Some(Box::new(move |line: String| {
            let _ = printer.print(line + "\n");
        })));
    }
    loop {
        match editor.readline("> ") {
            Ok(line) => {
                let line = line.trim();
                if !line.is_empty() {
                    let _ = editor.add_history_entry(line);
                    lines.push(line.to_owned());
                }
            }
            // Ctrl C stops the server cleanly.
            Err(ReadlineError::Interrupted) => lines.push("stop".to_owned()),
            Err(_) => break,
        }
    }
    crate::logs::set_console_sink(None);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_and_dumb_terminals_read_plain_lines() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert!(plain_terminal(env(&[
            ("P_SERVER_UUID", "a1b2"),
            ("TERM", "xterm")
        ])));
        assert!(plain_terminal(env(&[("TERM", "dumb")])));
        assert!(!plain_terminal(env(&[("TERM", "xterm-256color")])));
        assert!(!plain_terminal(env(&[])));
    }

    #[test]
    fn completion_round_trip() {
        let queue: CompletionQueue = Arc::new(SegQueue::new());
        let game = queue.clone();
        let worker = std::thread::spawn(move || {
            loop {
                if let Some(c) = game.pop() {
                    let _ = c.reply.send((5, vec![format!("{}x", c.line)]));
                    return;
                }
                std::thread::yield_now();
            }
        });
        assert_eq!(ask(&queue, "time "), (5, vec!["time x".to_owned()]));
        worker.join().unwrap();
        // Nobody answers, so nothing is offered.
        let lonely: CompletionQueue = Arc::new(SegQueue::new());
        let start = std::time::Instant::now();
        assert_eq!(ask(&lonely, "ab"), (2, Vec::new()));
        assert!(start.elapsed() >= COMPLETION_WAIT);
    }
}
