//! Uploads to real servers, which `tools/test-servers.sh` starts.

use pickpic_core::naming::Context;
use pickpic_core::server::{Problem, Protocol, Server};
use pickpic_core::timezone::Zone;
use pickpic_core::upload::Source;
use std::path::Path;

fn context() -> Context {
    Context { counter: 7, ..Context::now(0, 0, Zone::System) }
}

/// Uploads it and returns the link.
fn send(server: &Server, password: Option<&str>, name: &str, content: &[u8]) -> anyhow::Result<String> {
    Ok(server.upload(password, &mut Source::from_bytes(name, content.to_vec()), &context())?.url)
}

fn problem(result: anyhow::Result<String>) -> Problem {
    let error = result.unwrap_err();
    error.downcast_ref::<Problem>().unwrap_or_else(|| panic!("{error:#}")).clone()
}

fn noise(size: u32) -> Vec<u8> {
    (0..size).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

const S3_SECRET: Option<&str> = Some("top/secret+key");

fn s3() -> Server {
    Server {
        protocol: Protocol::S3,
        host: "http://127.0.0.1:7070".into(),
        user: "tester".into(),
        bucket: "shots".into(),
        ..Server::default()
    }
}

#[test]
#[ignore = "needs a server"]
fn s3_takes_files() {
    let mut server = Server { folder: "/screens/".into(), subfolder: "%i/a b".into(), ..s3() };
    let content = noise(20_000_000);
    let link = send(&server, S3_SECRET, "圖 1+2.png", &content).unwrap();
    assert_eq!(link, "http://127.0.0.1:7070/shots/screens/7/a%20b/%E5%9C%96%201%2B2.png");
    assert!(std::fs::read("/srv/s3/shots/screens/7/a b/圖 1+2.png").unwrap() == content);

    server = Server { host: "http://s3.test:7070".into(), path_style: false, ..s3() };
    server.address = "https://cdn.example/x".into();
    assert_eq!(send(&server, S3_SECRET, "empty.txt", b"").unwrap(), "https://cdn.example/x/empty.txt");
    assert_eq!(std::fs::read("/srv/s3/shots/empty.txt").unwrap(), b"");
}

#[test]
#[ignore = "needs a server"]
fn s3_explains_what_is_wrong() {
    assert_eq!(problem(send(&s3(), None, "a", b"")), Problem::Password { refused: false });
    assert_eq!(problem(send(&s3(), Some("wrong"), "a", b"")), Problem::Password { refused: true });
    let failure = |server: Server| send(&server, S3_SECRET, "a", b"").unwrap_err().to_string();
    let unknown = failure(Server { user: "nobody".into(), ..s3() });
    assert!(unknown.starts_with("InvalidAccessKeyId: "), "{unknown}");
    let missing = failure(Server { bucket: "other".into(), ..s3() });
    assert!(missing.starts_with("NoSuchBucket: "), "{missing}");
    let elsewhere = failure(Server { host: "http://127.0.0.1:9".into(), ..s3() });
    assert!(elsewhere.starts_with("127.0.0.1:9: "), "{elsewhere}");
}

#[test]
#[ignore = "needs a server"]
fn a_test_leaves_nothing_behind() {
    let mut server = Server { folder: "tested".into(), ..s3() };
    let tested = server.test(S3_SECRET, &context()).unwrap();
    assert_eq!(tested.link, "http://127.0.0.1:7070/shots/tested/pickpic-test.txt");
    assert_eq!((tested.left, tested.unreachable), (None, None));
    assert!(!Path::new("/srv/s3/shots/tested/pickpic-test.txt").exists());
    // Reading needs a signature there, so this is not a public address.
    server.address = "http://127.0.0.1:7070/shots/tested".into();
    assert_eq!(server.test(S3_SECRET, &context()).unwrap().unreachable.unwrap(), "HTTP 403");
}
