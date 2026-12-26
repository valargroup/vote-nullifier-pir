//! Offline CLI acceptance tests replaying the first eleven mainnet blocks with Bonsai coins.
//! `tests/verify_root.rs` covers the block transport that both commands share.
#![cfg(feature = "zakura")]

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

use zakura_chain::{
    block::Block,
    serialization::{ZcashDeserialize, ZcashSerialize},
};

const RAW: [&[u8]; 11] = [
    include_bytes!("fixtures/address-list/mainnet-3685000.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685001.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685002.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685003.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685004.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685005.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685006.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685007.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685008.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685009.bin"),
    include_bytes!("fixtures/address-list/mainnet-3685010.bin"),
];
const LIST: &str = include_str!("fixtures/address-list/list-3685010.txt");

fn snapshot() -> serde_json::Value {
    serde_json::from_str(include_str!("fixtures/address-list/snapshot.json")).unwrap()
}

struct Node {
    url: String,
    requests: Arc<AtomicUsize>,
}

impl Node {
    /// Serve the real blocks by hash, after `tamper` changed or removed some.
    fn start(tamper: impl FnOnce(&mut HashMap<String, Vec<u8>>)) -> Self {
        let mut blocks = RAW
            .into_iter()
            .map(|raw| (hash(raw), raw.to_vec()))
            .collect();
        tamper(&mut blocks);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim().to_ascii_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                count.fetch_add(1, Ordering::Relaxed);
                let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let block = blocks.get(request["params"][0].as_str().unwrap());
                let answer =
                    serde_json::json!({"id": 1, "result": block.map(hex::encode)}).to_string();
                write!(
                    reader.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        Self { url, requests }
    }
}

fn hash(raw: &[u8]) -> String {
    Block::zcash_deserialize(raw).unwrap().hash().to_string()
}

fn run(node: &Node, out: &Path, overrides: &[(&str, &str)]) -> Output {
    let snapshot = snapshot();
    let mut args = HashMap::from([
        ("--zcash-network", "main"),
        ("--height", "3685010"),
        (
            "--trusted-block-hash",
            snapshot["trusted_block_hash"].as_str().unwrap(),
        ),
        ("--block-rpc-url", &node.url),
        ("--out", out.to_str().unwrap()),
    ]);
    args.extend(overrides.iter().copied());
    Command::new(env!("CARGO_BIN_EXE_nf-server"))
        .arg("address-list")
        .args(args.into_iter().flat_map(|(name, value)| [name, value]))
        .output()
        .unwrap()
}

#[test]
fn builds_the_mainnet_list_and_prints_only_json() {
    let node = Node::start(|_| {});
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("list.txt");
    let expected = snapshot();
    let root = expected["address_list_root"].as_str().unwrap();

    let output = run(&node, &out, &[("--expected-root", root)]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&result[name], value, "{name}");
    }
    assert_eq!(result["matches"], true);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), LIST);
    assert_eq!(node.requests.load(Ordering::Relaxed), 11);
}

#[test]
fn a_different_root_fails_with_both_roots_and_no_list() {
    let node = Node::start(|_| {});
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("list.txt");
    let output = run(&node, &out, &[("--expected-root", &"00".repeat(32))]);
    assert!(!output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["matches"], false);
    assert_eq!(result["expected_root"], "00".repeat(32));
    assert_eq!(result["address_list_root"], snapshot()["address_list_root"]);
    assert!(!out.exists());
}

#[test]
fn a_node_that_hides_something_gets_no_list() {
    let hide_block: fn(&mut HashMap<String, Vec<u8>>) = |blocks| {
        blocks.remove(&hash(RAW[5]));
    };
    let hide_transaction: fn(&mut HashMap<String, Vec<u8>>) = |blocks| {
        let mut block = Block::zcash_deserialize(RAW[5]).unwrap();
        let spend = block
            .transactions
            .iter()
            .position(|transaction| !transaction.pq_inputs().is_empty())
            .unwrap();
        block.transactions.remove(spend);
        blocks.insert(hash(RAW[5]), block.zcash_serialize_to_vec().unwrap());
    };
    for (hide, reason) in [
        (hide_block, "fetch block at height 3685005"),
        (hide_transaction, "Merkle root mismatch at height 3685005"),
    ] {
        let node = Node::start(hide);
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("list.txt");
        let output = run(&node, &out, &[]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!out.exists());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn invalid_arguments_fail_before_network_access() {
    let node = Node::start(|_| {});
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("list.txt");
    for invalid in [
        ("--height", "3684990"),
        ("--height", "3685005"),
        ("--zcash-network", "test"),
        ("--trusted-block-hash", "invalid"),
        ("--expected-root", "invalid"),
        ("--out", "missing-folder/list.txt"),
    ] {
        let output = run(&node, &out, &[invalid]);
        assert!(!output.status.success(), "{invalid:?}");
        assert!(output.stdout.is_empty());
    }
    assert!(!out.exists());
    assert_eq!(node.requests.load(Ordering::Relaxed), 0);
}
