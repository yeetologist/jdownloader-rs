use crate::{App, Message, cli::Cli, model::Command};
use iced::widget::text_editor::{Action, Edit};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const SIZE: usize = 48 * 1024;

fn server(release: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let release = Arc::clone(&release);
            thread::spawn(move || {
                let mut stream = stream;
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read_exact(&mut byte).is_ok() {
                    head.push(byte[0]);
                }
                let slow = head.starts_with(b"GET /slow");
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n"
                );
                for chunk in vec![b'z'; SIZE].chunks(4096) {
                    if stream.write_all(chunk).is_err() {
                        return;
                    }
                    if slow && !release.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(200));
                    }
                }
            });
        }
    });
    url
}

fn until(mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !check() {
        assert!(Instant::now() < deadline, "timed out");
        thread::sleep(Duration::from_millis(50));
    }
}

fn paste(text: &str) -> Message {
    Message::Edit(Action::Edit(Edit::Paste(Arc::new(text.into()))))
}

#[test]
#[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
fn active_run_keeps_linkgrabber_and_queue_live() {
    let dir = tempfile::tempdir().unwrap();
    let release = Arc::new(AtomicBool::new(false));
    let url = server(Arc::clone(&release));
    let Some(cli) = Cli::built(dir.path()) else {
        panic!("set JD_DESKTOP_TEST_CLI");
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (mut app, _) = App::boot(cli.clone());
    let refresh = |app: &mut App| {
        let data = runtime.block_on(cli.refresh());
        let _ = app.update(Message::Loaded(data));
    };
    refresh(&mut app);
    let first = format!("{url}/slow/first.bin");
    runtime
        .block_on(cli.call(
            &["add", &first, "--output", "first.bin"],
            None,
            crate::cli::Error::Promote,
        ))
        .unwrap();
    refresh(&mut app);
    let _ = app.update(Message::Run(Command::Start));
    assert!(app.model.running);
    let start = runtime.spawn({
        let cli = cli.clone();
        async move { cli.run(Command::Start, String::new()).await }
    });
    until(|| {
        runtime
            .block_on(cli.status())
            .is_ok_and(|jobs| jobs.iter().any(|j| j.state == "Running"))
    });
    let batch = format!("{url}/fast/a.bin?token=visible\n{url}/fast/b.bin\n");
    let _ = app.update(paste(&batch));
    assert_eq!(app.model.editor.text(), batch);
    assert!(app.model.enabled(Command::Grab));
    let _ = app.update(Message::Run(Command::Grab));
    assert_eq!(app.model.collecting.len(), 1);
    let _ = app.update(Message::Edit(Action::SelectAll));
    let _ = app.update(paste(&format!("{url}/fast/c.bin")));
    let newer = app.model.input.clone();
    let grabbed = runtime.block_on(cli.run(Command::Grab, batch.clone()));
    let _ = app.update(Message::Collected(batch, grabbed));
    assert_eq!(app.model.error, None);
    assert_eq!(app.model.input, newer);
    refresh(&mut app);
    assert_eq!(app.model.data.links.len(), 1);
    assert!(app.model.enabled(Command::PromoteAll));
    let _ = app.update(Message::Run(Command::PromoteAll));
    let promoted = runtime.block_on(cli.run(Command::PromoteAll, String::new()));
    let _ = app.update(Message::Finished(Command::PromoteAll, promoted));
    assert_eq!(app.model.error, None);
    assert!(app.model.notice.contains("active run"));
    until(|| {
        runtime
            .block_on(cli.call(&["list"], None, crate::cli::Error::Read))
            .is_ok_and(|list| list.contains("2 Completed") && list.contains("1 Running"))
    });
    release.store(true, Ordering::Relaxed);
    assert_eq!(runtime.block_on(start).unwrap(), Ok(()));
    let _ = app.update(Message::Finished(Command::Start, Ok(())));
    refresh(&mut app);
    assert!(!app.model.running);
    let states: Vec<_> = app
        .model
        .data
        .jobs
        .values()
        .map(|j| j.state.as_str())
        .collect();
    assert_eq!(states, ["Completed", "Completed"]);
    assert_eq!(std::fs::read(dir.path().join("b.bin")).unwrap().len(), SIZE);
}
