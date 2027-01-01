//! Packages over HTTP (#275, ADR 0210): what the hub signs and serves, what it refuses, and that it goes on after an upload which
//! ends the process that checks it.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use civbb_format::cost::CostProfile;
use civbb_format::material::{ColorSpace, ImageFormat, Texture};
use civbb_format::package::{ContentKind, Header, Platform};
use civbb_format::{BlobId, Document, FORMAT_VERSION, Package, ReadLimits, SigningKey, VerifyingKey};
use civbb_protocol::hex;
use image::{GrayImage, ImageFormat as Encoding};
use serde_json::{Value, json};

use crate::client::{Request, Server, text};

fn error(code: &str) -> Value {
    json!({ "error": code })
}

/// A square PNG of one grey, a few kilobytes whatever its size.
pub fn png(side: u32, grey: u8) -> Vec<u8> {
    let mut png = Vec::new();
    let image = GrayImage::from_pixel(side, side, [grey].into());
    image.write_to(&mut Cursor::new(&mut png), Encoding::Png).unwrap();
    png
}

/// The lean avatar with these textures.
fn avatar(textures: &[Vec<u8>]) -> (Package, Document) {
    let mut package = Package {
        header: Header {
            format_version: FORMAT_VERSION,
            compiler: "test".into(),
            kind: ContentKind::Avatar,
            platform: Platform::Desktop,
            root: BlobId([0; 32]),
            cost: None,
        },
        blobs: BTreeMap::new(),
    };
    let mut document = civbb_corpus::generate(&civbb_corpus::lean());
    document.textures = (textures.iter().enumerate())
        .map(|(i, bytes)| Texture {
            name: format!("t{i}"),
            format: ImageFormat::Png,
            color_space: ColorSpace::Srgb,
            blob: package.add_blob(bytes.clone()),
        })
        .collect();
    (package, document)
}

/// Signed by a creator, whom the hub does not know.
fn signed(package: &Package) -> Vec<u8> {
    package.encode_signed(&SigningKey::from_bytes(&[7; 32]))
}

pub fn built(textures: &[Vec<u8>]) -> Vec<u8> {
    let (package, document) = avatar(textures);
    signed(&package.with_document(&document))
}

fn upload(hub: &Server, token: &str, file: &[u8]) -> (u16, Value) {
    hub.send(Request::new("POST", "/v1/packages").token(token).file(file))
}

fn list(hub: &Server, token: &str) -> Value {
    let (status, all) = hub.send(Request::new("GET", "/v1/packages").token(token));
    assert_eq!(status, 200);
    all["packages"].clone()
}

fn remove(hub: &Server, token: &str, id: &str) -> (u16, Value) {
    hub.send(Request::new("DELETE", "/v1/packages/{id}").token(token).id(id))
}

/// The status and the body of a download.
fn download(hub: &Server, token: &str, id: &str) -> (u16, Vec<u8>) {
    let request = format!(
        "GET /v1/packages/{id} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {token}\r\n\r\n"
    );
    let answer = hub.raw_bytes(request.as_bytes());
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n").expect("a head");
    let status = std::str::from_utf8(&answer[9..12]).unwrap().parse().unwrap();
    (status, answer[end + 4..].to_vec())
}

/// The files in the hub's folder of packages: those it keeps, and those on their way.
pub fn files(hub: &Server) -> (usize, usize) {
    let count = |path: &Path| {
        let all = std::fs::read_dir(path).unwrap();
        all.filter(|e| e.as_ref().unwrap().path().is_file()).count()
    };
    let folder = hub.data.join("packages");
    (count(&folder), count(&folder.join("incoming")))
}

#[test]
fn what_passes_is_signed_by_the_hub_and_keeps_its_id() {
    let hub = Server::start(|_| ());
    let (_, anna) = hub.signed_in("Anna");
    let (_, ben) = hub.signed_in("Ben");
    let (package, document) = avatar(&[png(64, 1), png(32, 2)]);
    let package = package.with_document(&document);
    let file = signed(&package);
    let id = hex::encode(&package.id().0);

    let (status, stored) = upload(&hub, &anna, &file);
    assert_eq!((status, text(&stored["id"])), (201, id.clone()), "{stored}");
    assert_eq!(
        (&stored["platform"], &stored["bytes"]),
        (&json!("desktop"), &json!(file.len()))
    );
    assert_eq!(stored["name"], json!(document.name));
    // Counted by the hub: both textures as they are in memory.
    let root = package.blob(package.header.root).unwrap().len() as u64;
    let cost = CostProfile::count(&document, 4 * (64 * 64 + 32 * 32), root);
    assert_eq!(stored["cost"], serde_json::to_value(cost).unwrap());
    assert_eq!(list(&hub, &anna), json!([stored]));
    assert_eq!(list(&hub, &ben), json!([]));

    // Whoever has an account gets it, signed by the hub and by nobody else.
    let (_, key) = hub.send(Request::new("GET", "/v1/package-key"));
    let key = VerifyingKey::from_bytes(&hex::array(&text(&key["public_key"])).unwrap()).unwrap();
    let (status, served) = download(&hub, &ben, &id);
    assert_eq!(status, 200);
    let read = Package::decode_verified(&served, &key, &ReadLimits::default()).expect("the hub's signature");
    assert_eq!((read.id(), &read), (package.id(), &package));
    assert_eq!(download(&hub, "", &id).0, 401);
    for wrong in [&id[1..], &id.to_uppercase(), &"0".repeat(64), "..%2Fpackage.key"] {
        assert_eq!(download(&hub, &ben, wrong).0, 404, "{wrong}");
    }

    // Two may have the same. It stays until neither has it.
    assert_eq!(remove(&hub, &ben, &id), (404, error("not_found")));
    assert_eq!(upload(&hub, &ben, &served).0, 201);
    assert_eq!(upload(&hub, &ben, &served).0, 201, "again");
    assert_eq!(remove(&hub, &anna, &id).0, 204);
    assert_eq!(list(&hub, &anna), json!([]));
    assert_eq!((download(&hub, &anna, &id).0, files(&hub)), (200, (1, 0)));
    assert_eq!(remove(&hub, &ben, &id).0, 204);
    assert_eq!((download(&hub, &anna, &id).0, files(&hub)), (404, (0, 0)));
}

/// Each breaks one rule of an avatar that passes; the hub says which.
#[test]
fn hostile_packages_are_refused_and_the_hub_goes_on() {
    let hub = Server::start(|_| ());
    let small = || avatar(&[png(16, 1)]);
    let with = |change: &dyn Fn(&mut Package, &mut Document)| {
        let (mut package, mut document) = small();
        change(&mut package, &mut document);
        let mut package = package.with_document(&document);
        // What is in the header but not made from the document.
        if document.name == "a world" {
            package.header.kind = ContentKind::World;
        }
        signed(&package)
    };
    let good = with(&|_, _| ());
    let flipped = |at: usize| {
        let mut file = good.clone();
        file[at] ^= 1;
        file
    };
    let ktx2 = include_bytes!("../../client/tests/data/uastc.ktx2");
    let measured = CostProfile {
        gpu: civbb_format::cost::GpuCost {
            measured_us: Some(1.0),
            ..Default::default()
        },
        ..CostProfile::default()
    };
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("truncated", Vec::new()),
        ("not a CIVBB package", b"PK\x03\x04 no package at all".to_vec()),
        ("container version", flipped(8)),
        ("limit exceeded: manifest", flipped(15)),
        ("does not match its hash", flipped(good.len() - 1)),
        ("truncated", good[..good.len() - 1].to_vec()),
        ("trailing bytes", [&good[..], b"x"].concat()),
        (
            "format version",
            with(&|p, _| p.header.format_version = FORMAT_VERSION + 1),
        ),
        ("disagree", with(&|_, d| d.name = "a world".into())),
        (
            "it is an item",
            with(&|_, d| {
                let (position, rotation) = ([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
                let grip = civbb_format::item::Grip { position, rotation };
                d.role = civbb_format::Role::Item(civbb_format::Item {
                    grip,
                    wear: None,
                    effects: None,
                });
            }),
        ),
        ("invalid avatar", with(&|_, d| d.meshes[0].node = 1 << 20)),
        ("invalid avatar", with(&|_, d| d.textures[0].blob = BlobId([1; 32]))),
        (
            "does not use blob",
            with(&|p, _| {
                p.add_blob(b"a film".to_vec());
            }),
        ),
        (
            "texture \"t0\"",
            with(&|p, d| {
                p.blobs.clear();
                d.textures[0].blob = p.add_blob(b"no image".to_vec());
            }),
        ),
        (
            "texture \"t0\"",
            with(&|p, d| {
                p.blobs.clear();
                d.textures[0].blob = p.add_blob(ktx2[..ktx2.len() / 2].to_vec());
                d.textures[0].format = ImageFormat::Ktx2;
            }),
        ),
        ("measured cost", with(&|p, _| p.header.cost = Some(measured.clone()))),
        (
            "another cost",
            with(&|p, _| p.header.cost = Some(CostProfile::default())),
        ),
        (
            "its textures take more",
            with(&|p, d| {
                p.blobs.clear();
                d.textures[0].blob = p.add_blob(png(8192, 1));
                d.textures = vec![d.textures[0].clone(); 9];
            }),
        ),
    ];
    let accounts = ["Anna", "Ben", "Cem"].map(|name| hub.signed_in(name).1);
    for (i, (why, file)) in cases.iter().enumerate() {
        let start = Instant::now();
        let (status, answer) = upload(&hub, &accounts[i / 8], file);
        slow(start, why);
        assert_eq!((status, &answer["error"]), (422, &json!("package")), "{why}: {answer}");
        let reason = text(&answer["reason"]);
        assert!(reason.contains(why), "{why}: {reason}");
        assert_eq!(files(&hub), (0, 0), "{why}");
    }
    let start = Instant::now();
    let (status, stored) = upload(&hub, &accounts[2], &good);
    slow(start, "the good one");
    assert_eq!(status, 201, "{stored}");
    // What is still to come is dropping the hub, which waits for its tasks.
    eprintln!("done");
}

/// Says which step of a test that is ended for its time was the slow one (#410).
fn slow(since: Instant, what: &str) {
    let took = since.elapsed();
    if took > Duration::from_secs(1) {
        eprintln!("{what}: {:.1} s", took.as_secs_f32());
    }
}

#[test]
fn a_check_that_takes_too_much_memory_ends_and_the_hub_goes_on() {
    // 320 MiB while it is decoded, from a few kilobytes.
    let large = built(&[png(8192, 1)]);
    assert!(large.len() < 1 << 20);
    let small = built(&[png(16, 1)]);
    let hub = Server::start(|c| c.packages.check_mib = 200);
    let (_, anna) = hub.signed_in("Anna");
    let (status, answer) = upload(&hub, &anna, &large);
    assert_eq!(status, 422, "{answer}");
    let reason = text(&answer["reason"]);
    assert!(reason.contains("too much memory or time"), "{reason}");
    assert_eq!(files(&hub), (0, 0));
    assert_eq!(upload(&hub, &anna, &small).0, 201);

    // With the usual limit it passes.
    let hub = Server::start(|_| ());
    let (status, answer) = upload(&hub, &hub.signed_in("Anna").1, &large);
    assert_eq!(status, 201, "{answer}");
}

#[test]
fn a_checker_that_does_not_run_is_the_hubs_fault() {
    let hub = Server::start(|c| c.checker = "no-such-program".into());
    let (_, anna) = hub.signed_in("Anna");
    assert_eq!(upload(&hub, &anna, &built(&[])), (500, error("internal")));
}

#[test]
fn uploads_are_limited_in_size_and_number() {
    let hub = Server::start(|c| {
        c.packages.mib = 1;
        c.packages.per_account = 1;
    });
    let (_, anna) = hub.signed_in("Anna");
    let head = |more: &str| {
        format!(
            "POST /v1/packages HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer {anna}\r\n{more}\r\n"
        )
    };
    // Refused by its length alone, and while a client asks first, before a byte is sent.
    let long = hub.raw(head(&format!("Content-Length: {}\r\n", (1 << 20) + 1)).as_bytes());
    assert!(long.ends_with("{\"error\":\"too_large\"}"), "{long}");
    let without = hub.raw((head("Transfer-Encoding: chunked\r\n") + "1\r\nx\r\n0\r\n\r\n").as_bytes());
    assert!(without.ends_with("{\"error\":\"body\"}"), "{without}");

    // One at a time; one that ends halfway leaves nothing and frees the place.
    let first = built(&[]);
    let mut half = TcpStream::connect(hub.address).unwrap();
    let begun = head(&format!("Content-Length: {}\r\nExpect: 100-continue\r\n", first.len()));
    half.write_all(begun.as_bytes()).unwrap();
    let mut go = [0; 25];
    half.read_exact(&mut go).unwrap();
    assert_eq!(&go, b"HTTP/1.1 100 Continue\r\n\r\n");
    half.write_all(&first[..first.len() / 2]).unwrap();
    assert_eq!(upload(&hub, &anna, &first), (429, error("rate")));
    drop(half);
    let start = std::time::Instant::now();
    while files(&hub).1 > 0 {
        assert!(start.elapsed().as_secs() < 20, "the half stays");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let (mut status, mut answer) = (429, Value::Null);
    while status == 429 && start.elapsed().as_secs() < 20 {
        (status, answer) = upload(&hub, &anna, &first);
    }
    assert_eq!(status, 201, "{answer}");

    // The account is full, which it hears before it sends anything.
    let full = hub.raw(head("Content-Length: 1000\r\nExpect: 100-continue\r\n").as_bytes());
    assert!(
        full.starts_with("HTTP/1.1 409") && full.ends_with("{\"error\":\"full\"}"),
        "{full}"
    );
}

#[test]
fn a_hub_that_starts_anew_keeps_the_packages_and_nothing_else() {
    let first = Server::start(|_| ());
    let (_, anna) = first.signed_in("Anna");
    let (_, stored) = upload(&first, &anna, &built(&[]));
    let id = text(&stored["id"]);
    let folder = first.data.join("packages");
    std::fs::write(folder.join(format!("{}.civpkg", "0".repeat(64))), "nobody's").unwrap();
    std::fs::write(folder.join("incoming").join("half"), "left behind").unwrap();
    assert_eq!(files(&first), (2, 1));

    let second = Server::start(|c| c.data = first.data.clone());
    assert_eq!(files(&first), (1, 0));
    assert_eq!(download(&second, &anna, &id), download(&first, &anna, &id));
    let keys = [&first, &second].map(|hub| hub.send(Request::new("GET", "/v1/package-key")));
    assert_eq!(keys[0], keys[1]);
}

/// Runs `sql` on the hub's database, as no request can.
fn change(hub: &Server, sql: &str, values: impl rusqlite::Params) {
    let database = rusqlite::Connection::open(hub.data.join("hub.db")).unwrap();
    assert!(database.execute(sql, values).unwrap() > 0, "{sql}");
}

#[test]
fn an_outdated_package_is_marked_and_takes_no_room() {
    let first = Server::start(|c| c.packages.per_account = 1);
    let (_, anna) = first.signed_in("Anna");
    let (status, old) = upload(&first, &anna, &built(&[]));
    assert_eq!((status, &old["outdated"]), (201, &json!(false)), "{old}");
    change(&first, "UPDATE packages SET format = ?1", [FORMAT_VERSION - 1]);

    let second = Server::start(|c| {
        c.data = first.data.clone();
        c.packages.per_account = 1;
    });
    assert_eq!(list(&second, &anna)[0]["outdated"], json!(true));
    let (status, new) = upload(&second, &anna, &built(&[png(8, 1)]));
    assert_eq!((status, &new["outdated"]), (201, &json!(false)), "{new}");
    let listed = list(&second, &anna);
    let mut marks: Vec<_> = (listed.as_array().unwrap().iter())
        .map(|p| (text(&p["id"]), p["outdated"] == json!(true)))
        .collect();
    marks.sort_by_key(|m| m.1);
    assert_eq!(marks, [(text(&new["id"]), false), (text(&old["id"]), true)]);
    assert_eq!(upload(&second, &anna, &built(&[png(8, 2)])), (409, error("full")));
}

#[test]
fn a_hub_reads_the_versions_that_its_database_does_not_note_from_the_files() {
    let first = Server::start(|_| ());
    let (_, anna) = first.signed_in("Anna");
    let [current, garbage, gone] = [1, 2, 3].map(|grey| {
        let (status, stored) = upload(&first, &anna, &built(&[png(8, grey)]));
        assert_eq!(status, 201, "{stored}");
        text(&stored["id"])
    });
    // As the step of the database that added the column leaves it.
    change(&first, "UPDATE packages SET format = NULL", []);
    let folder = first.data.join("packages");
    std::fs::write(folder.join(format!("{garbage}.civpkg")), "garbage").unwrap();
    std::fs::remove_file(folder.join(format!("{gone}.civpkg"))).unwrap();

    let second = Server::start(|c| c.data = first.data.clone());
    let listed = list(&second, &anna);
    let outdated = |id: &str| {
        let all = listed.as_array().unwrap();
        all.iter().find(|p| text(&p["id"]) == id).unwrap()["outdated"].clone()
    };
    assert_eq!(
        [&current, &garbage, &gone].map(|id| outdated(id)),
        [json!(false), json!(true), json!(true)]
    );
}
