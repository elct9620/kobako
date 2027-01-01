use std::net::{TcpListener, UdpSocket};
use std::thread;

use simple_dns::ResourceRecord;
use simple_dns::rdata::{A, AAAA, CNAME};

use super::super::tests::wait_for;
use super::*;

/// A reply to `query` carrying `answers`, with `rcode`, truncated or not.
fn reply_to(
    query: &[u8],
    answers: &[(&str, RData<'static>)],
    rcode: RCODE,
    truncated: bool,
) -> Vec<u8> {
    let query = Packet::parse(query).expect("a query");
    let mut reply = Packet::new_reply(query.id());
    *reply.rcode_mut() = rcode;
    if truncated {
        reply.set_flags(PacketFlag::TRUNCATION);
    }
    reply.questions = query.questions.clone();
    for (owner, rdata) in answers {
        reply.answers.push(ResourceRecord::new(
            Name::new_unchecked(owner),
            CLASS::IN,
            60,
            rdata.clone(),
        ));
    }
    reply.build_bytes_vec().expect("the reply builds")
}

/// The type a query asks.
fn rtype_of(query: &[u8]) -> TYPE {
    match Packet::parse(query).expect("a query").questions[0].qtype {
        QTYPE::TYPE(rtype) => rtype,
        other => panic!("a stub asks one type, asked {other:?}"),
    }
}

fn a(octets: [u8; 4]) -> RData<'static> {
    RData::A(A {
        address: u32::from(Ipv4Addr::from(octets)),
    })
}

fn aaaa(ip: Ipv6Addr) -> RData<'static> {
    RData::AAAA(AAAA {
        address: u128::from(ip),
    })
}

/// A UDP server on loopback answering each query `answer` makes of it.
fn serve_udp(answer: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + 'static) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("a loopback UDP socket");
    let addr = socket.local_addr().unwrap();
    thread::spawn(move || {
        let mut buffer = [0u8; 512];
        while let Ok((read, peer)) = socket.recv_from(&mut buffer) {
            if let Some(reply) = answer(&buffer[..read]) {
                let _ = socket.send_to(&reply, peer);
            }
        }
    });
    addr
}

/// A loopback TCP listener and a UDP socket on one port, as a nameserver
/// answers both. Another test may take the UDP port a listener's port leaves
/// free, so a port taken that way gives way to the next.
fn tcp_and_udp_on_one_port() -> (TcpListener, UdpSocket) {
    for _ in 0..64 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let port = listener.local_addr().unwrap().port();
        match UdpSocket::bind(("127.0.0.1", port)) {
            Ok(server) => return (listener, server),
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => continue,
            Err(err) => panic!("the same port over UDP: {err}"),
        }
    }
    panic!("no loopback port free over both TCP and UDP in 64 tries");
}

/// Servers that answer all they are asked, given as long as `wait_for` waits,
/// so a busy host's late answer still counts.
fn conf_of(nameservers: Vec<SocketAddr>) -> Conf {
    Conf {
        nameservers,
        timeout: Duration::from_secs(10),
        attempts: 1,
    }
}

/// Servers a test keeps silent, so each silence ends soon; an answer a busy
/// host sends too late is asked for again, until `wait_for` gives up.
fn conf_of_silent(nameservers: Vec<SocketAddr>) -> Conf {
    Conf {
        timeout: Duration::from_secs(1),
        attempts: u32::MAX,
        ..conf_of(nameservers)
    }
}

#[test]
fn resolv_conf_reads_up_to_three_servers_and_caps_its_options() {
    let conf = Conf::parse(
        "# comment\nnameserver 10.0.0.1\nnameserver bogus\nnameserver ::1\nnameserver 10.0.0.2\n\
         nameserver 10.0.0.3\noptions ndots:2 timeout:99 attempts:9\n",
    );
    assert_eq!(
        conf,
        Conf {
            nameservers: vec![
                "10.0.0.1:53".parse().unwrap(),
                "[::1]:53".parse().unwrap(),
                "10.0.0.2:53".parse().unwrap(),
            ],
            timeout: Duration::from_secs(RES_MAXRETRANS),
            attempts: RES_MAXRETRY,
        },
        "resolv.conf must yield at most MAXNS servers it can read, its timeout and attempts \
         capped as res_init caps them"
    );
}

#[test]
fn a_resolv_conf_naming_no_server_asks_the_local_one() {
    assert_eq!(
        Conf::parse("search example.com\n"),
        Conf {
            nameservers: vec!["127.0.0.1:53".parse().unwrap()],
            timeout: Duration::from_secs(RES_TIMEOUT),
            attempts: RES_DFLRETRY,
        },
        "a resolv.conf naming no server must ask 127.0.0.1 with glibc's default timeout and \
         attempts, as res_init does"
    );
}

#[test]
fn hosts_answers_each_address_naming_the_name() {
    let hosts = "127.0.0.1 localhost\n# ::2 localhost\n::1 ip6-localhost LOCALHOST\n\
                 10.0.0.9 other\n127.0.0.1 localhost.localdomain localhost\n";
    assert_eq!(
        (
            hosts_answer_of(hosts, "localhost"),
            hosts_answer_of(hosts, "missing")
        ),
        (
            Some(vec![
                "127.0.0.1".parse().unwrap(),
                "::1".parse().unwrap(),
                "127.0.0.1".parse().unwrap()
            ]),
            None
        ),
        "/etc/hosts must answer the address of every line an alias names, in any case, in its \
         order, skipping comments, and answer nothing for a name it lacks"
    );
}

#[test]
fn a_reply_counts_only_for_its_own_question_and_the_names_it_leads_to() {
    let query = encode_query(7, "app.test", TYPE::A).unwrap();
    let reply = reply_to(
        &query,
        &[
            (
                "app.test",
                RData::CNAME(CNAME(Name::new_unchecked("edge.test"))),
            ),
            ("edge.test", a([93, 184, 216, 34])),
            ("victim.test", a([10, 0, 0, 1])),
        ],
        RCODE::NoError,
        false,
    );
    assert_eq!(
        (
            reply_of(&reply, 7, "APP.test", TYPE::A),
            reply_of(&reply, 8, "app.test", TYPE::A),
            reply_of(&reply, 7, "other.test", TYPE::A),
            reply_of(&reply, 7, "app.test", TYPE::AAAA),
        ),
        (
            Some(Reply::Answered(vec!["93.184.216.34".parse().unwrap()])),
            None,
            None,
            None
        ),
        "a reply must count only for the ID, name, and type it answers, and take only addresses \
         on the CNAME chain from the name asked"
    );
}

#[test]
fn a_reply_tells_a_missing_name_a_failing_server_and_a_truncation_apart() {
    let query = encode_query(1, "app.test", TYPE::A).unwrap();
    let with = |rcode, truncated| {
        reply_of(
            &reply_to(&query, &[], rcode, truncated),
            1,
            "app.test",
            TYPE::A,
        )
    };
    assert_eq!(
        (
            with(RCODE::NameError, false),
            with(RCODE::ServerFailure, false),
            with(RCODE::NoError, true)
        ),
        (
            Some(Reply::Answered(Vec::new())),
            Some(Reply::Failed),
            Some(Reply::Truncated)
        ),
        "NXDOMAIN must answer no address, SERVFAIL must fail the server, and TC must ask again"
    );
}

#[test]
fn an_error_holding_no_question_fails_the_server() {
    let query = encode_query(1, "app.test", TYPE::A).unwrap();
    let bare = |id: u16, rcode| {
        let mut reply = Packet::new_reply(id);
        *reply.rcode_mut() = rcode;
        let reply = reply.build_bytes_vec().expect("the reply builds");
        reply_of(&reply, 1, "app.test", TYPE::A)
    };
    assert_eq!(
        (
            bare(1, RCODE::Refused),
            bare(1, RCODE::ServerFailure),
            bare(1, RCODE::NotImplemented),
            bare(2, RCODE::Refused),
            bare(1, RCODE::NameError),
            reply_of(&query, 1, "app.test", TYPE::A),
        ),
        (
            Some(Reply::Failed),
            Some(Reply::Failed),
            Some(Reply::Failed),
            None,
            None,
            None
        ),
        "a name server's REFUSED, SERVFAIL, or NOTIMP holding no question must fail that server \
         at once, as glibc's send_dg skips the question's match there, and no other reply without \
         the question may count"
    );
}

// @behavior NW-308
#[test]
fn stray_replies_hold_neither_the_thread_nor_the_deadline() {
    let questions = [(1, TYPE::AAAA), (2, TYPE::A)];
    let query = encode_query(2, "app.test", TYPE::A).unwrap();
    let reply = reply_to(&query, &[], RCODE::NoError, false);
    let server = UdpSocket::bind("127.0.0.1:0").expect("a loopback UDP socket");
    let sent_strays_then_the_reply = || {
        let socket = WatchedSocket::connect_udp(server.local_addr().unwrap()).unwrap();
        let to = socket.socket.local_addr().unwrap();
        for datagram in [&b"stray"[..], b"stray", &reply] {
            server.send_to(datagram, to).expect("loopback takes it");
        }
        socket
    };

    let mut late = sent_strays_then_the_reply();
    let mut past_deadline = [None, None];
    let result = wait_for(late.collect(&mut past_deadline, questions, "app.test", Instant::now()));

    let mut timely = sent_strays_then_the_reply();
    let mut replies = [Some(Reply::Failed), None];
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut collect = Box::pin(timely.collect(&mut replies, questions, "app.test", deadline));
    let first = collect
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
    let timely_result = first.is_pending().then(|| wait_for(collect)).flatten();

    assert_eq!(
        (
            result.is_some_and(|result| result.is_ok()),
            past_deadline,
            first.is_pending(),
            timely_result.is_some_and(|result| result.is_ok()),
            replies,
        ),
        (
            true,
            [None, None],
            true,
            true,
            [Some(Reply::Failed), Some(Reply::Answered(Vec::new()))],
        ),
        "a name server sending replies to no question asked must neither keep a lookup past its \
         deadline nor keep the thread that asked from its own, and the true reply behind them \
         must still count"
    );
}

#[test]
fn a_server_answers_both_questions() {
    let server = serve_udp(|query| {
        let answer = match rtype_of(query) {
            TYPE::A => a([93, 184, 216, 34]),
            _ => aaaa("2606:2800::1".parse().unwrap()),
        };
        Some(reply_to(
            query,
            &[("app.test", answer)],
            RCODE::NoError,
            false,
        ))
    });
    assert_eq!(
        wait_for(ask(conf_of(vec![server]), "app.test".into())).map(|result| result.ok()),
        Some(Some(vec![
            "2606:2800::1".parse().unwrap(),
            "93.184.216.34".parse().unwrap()
        ])),
        "a name server's AAAA and A answers must both come back"
    );
}

#[test]
fn a_server_answering_one_question_gives_that_answer() {
    let lookup = |rcode: RCODE| {
        let server = serve_udp(move |query| match rtype_of(query) {
            TYPE::A => Some(reply_to(
                query,
                &[("app.test", a([93, 184, 216, 34]))],
                RCODE::NoError,
                false,
            )),
            _ if rcode == RCODE::NoError => None,
            _ => Some(reply_to(query, &[], rcode, false)),
        });
        wait_for(ask(conf_of_silent(vec![server]), "app.test".into())).map(|result| result.ok())
    };
    let a_only = Some(Some(vec!["93.184.216.34".parse().unwrap()]));
    assert_eq!(
        (lookup(RCODE::NoError), lookup(RCODE::ServerFailure)),
        (a_only.clone(), a_only),
        "a server that answers A but drops or fails AAAA must still give the A answer, as \
         glibc's send_dg takes the one reply it has"
    );
}

#[test]
fn a_question_lost_once_is_asked_again_alone() {
    let dropped = std::sync::atomic::AtomicBool::new(false);
    let server = serve_udp(move |query| match rtype_of(query) {
        TYPE::A if !dropped.swap(true, std::sync::atomic::Ordering::SeqCst) => None,
        TYPE::A => Some(reply_to(
            query,
            &[("app.test", a([93, 184, 216, 34]))],
            RCODE::NoError,
            false,
        )),
        _ => Some(reply_to(query, &[], RCODE::NoError, false)),
    });
    assert_eq!(
        wait_for(ask(conf_of_silent(vec![server]), "app.test".into())).map(|result| result.ok()),
        Some(Some(vec!["93.184.216.34".parse().unwrap()])),
        "a server whose A reply is lost once must be asked for A again alone, as glibc's \
         send_dg resends in single-request mode, and its answer taken"
    );
}

#[test]
fn a_silent_server_gives_way_to_the_next() {
    let silent = serve_udp(|_| None);
    let answering_server = serve_udp(|query| {
        let answer = match rtype_of(query) {
            TYPE::A => vec![("app.test", a([93, 184, 216, 34]))],
            _ => Vec::new(),
        };
        Some(reply_to(query, &answer, RCODE::NoError, false))
    });
    assert_eq!(
        wait_for(ask(
            conf_of_silent(vec![silent, answering_server]),
            "app.test".into()
        ))
        .map(|result| result.ok()),
        Some(Some(vec!["93.184.216.34".parse().unwrap()])),
        "a server silent past the timeout must give way to the next one in resolv.conf"
    );
}

// @behavior NW-228
#[test]
fn no_server_answering_is_a_temporary_failure_and_an_unaskable_name_no_name() {
    let silent = serve_udp(|_| None);
    let once = Conf {
        attempts: 1,
        ..conf_of_silent(vec![silent])
    };
    let long_label = format!("{}.test.", "a".repeat(64));
    assert_eq!(
        (
            wait_for(ask(once, "app.test".into())),
            wait_for(resolve(&long_label)),
        ),
        (
            Some(Err(LookupError::Again)),
            Some(Err(LookupError::NoName))
        ),
        "a lookup no name server answers must answer temporary-resolver-failure, as glibc's \
         EAI_AGAIN, and one whose name no query can carry name-unresolvable"
    );
}

#[test]
fn a_server_the_host_cannot_reach_gives_way_to_the_next() {
    let answering_server = serve_udp(|query| {
        let answer = match rtype_of(query) {
            TYPE::A => vec![("app.test", a([93, 184, 216, 34]))],
            _ => Vec::new(),
        };
        Some(reply_to(query, &answer, RCODE::NoError, false))
    });
    // Linux refuses a UDP connect to a link-local address naming no scope.
    let unreachable = "[fe80::1]:53".parse().unwrap();
    assert_eq!(
        wait_for(ask(
            conf_of(vec![unreachable, answering_server]),
            "app.test".into()
        )),
        Some(Ok(vec!["93.184.216.34".parse().unwrap()])),
        "a server the host cannot even connect to must give way to the next one in \
         resolv.conf, as res_send moves on when its connect fails"
    );
}

#[test]
fn a_truncated_reply_is_asked_again_over_tcp() {
    let (listener, server) = tcp_and_udp_on_one_port();
    let addr = server.local_addr().unwrap();
    thread::spawn(move || {
        let mut buffer = [0u8; 512];
        while let Ok((read, peer)) = server.recv_from(&mut buffer) {
            let truncated = rtype_of(&buffer[..read]) == TYPE::A;
            let _ = server.send_to(
                &reply_to(&buffer[..read], &[], RCODE::NoError, truncated),
                peer,
            );
        }
    });
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut length = [0u8; 2];
            stream.read_exact(&mut length).unwrap();
            let mut query = vec![0u8; usize::from(u16::from_be_bytes(length))];
            stream.read_exact(&mut query).unwrap();
            let reply = reply_to(
                &query,
                &[("app.test", a([93, 184, 216, 34]))],
                RCODE::NoError,
                false,
            );
            stream
                .write_all(&u16::try_from(reply.len()).unwrap().to_be_bytes())
                .unwrap();
            stream.write_all(&reply).unwrap();
        }
    });
    assert_eq!(
        wait_for(ask(conf_of(vec![addr]), "app.test".into())).map(|result| result.ok()),
        Some(Some(vec!["93.184.216.34".parse().unwrap()])),
        "a reply truncated over UDP must be asked again over TCP, and its answer taken"
    );
}

#[test]
fn a_cname_chain_is_followed_in_any_order_and_a_loop_ends() {
    let query = encode_query(7, "app.test", TYPE::A).unwrap();
    let cname = |target: &'static str| RData::CNAME(CNAME(Name::new_unchecked(target)));
    let reply = reply_to(
        &query,
        &[
            ("edge.test", a([93, 184, 216, 34])),
            ("hop.test", cname("edge.test")),
            ("app.test", cname("hop.test")),
            ("loop.test", cname("back.test")),
            ("back.test", cname("loop.test")),
        ],
        RCODE::NoError,
        false,
    );
    let loop_reply = reply_to(
        &encode_query(8, "loop.test", TYPE::A).unwrap(),
        &[
            ("loop.test", cname("back.test")),
            ("back.test", cname("loop.test")),
        ],
        RCODE::NoError,
        false,
    );
    assert_eq!(
        (
            reply_of(&reply, 7, "app.test", TYPE::A),
            reply_of(&loop_reply, 8, "loop.test", TYPE::A)
        ),
        (
            Some(Reply::Answered(vec!["93.184.216.34".parse().unwrap()])),
            Some(Reply::Answered(Vec::new()))
        ),
        "a reply's CNAME chain must be followed whatever order its records come in, and a chain \
         looping back must end with the addresses it reached"
    );
}

#[test]
fn a_server_down_the_list_waits_as_send_dg_shares_the_time() {
    let conf = Conf {
        nameservers: vec![
            "10.0.0.1:53".parse().unwrap(),
            "10.0.0.2:53".parse().unwrap(),
            "10.0.0.3:53".parse().unwrap(),
        ],
        timeout: Duration::from_secs(5),
        attempts: 1,
    };
    let short = Conf {
        timeout: Duration::from_secs(1),
        ..conf.clone()
    };
    assert_eq!(
        (
            [0, 1, 2].map(|place| conf.timeout_of(place)),
            short.timeout_of(1)
        ),
        ([5, 3, 6].map(Duration::from_secs), Duration::from_secs(1)),
        "the first server must wait the whole timeout, and each after it the timeout doubled \
         for its place, shared among the servers in whole seconds, and at least one, as glibc's \
         send_dg gives it"
    );
}

#[test]
fn a_name_res_hnok_refuses_answers_no_name_unasked() {
    assert_eq!(
        (
            [
                "app_1.test".to_string(),
                "a!b.test".to_string(),
                "-app.test".to_string(),
                "a..test".to_string(),
                format!("{}.test", "a".repeat(63)),
                format!("{}.test", "a".repeat(64)),
                format!("{}.{}", vec!["a".repeat(63); 3].join("."), "a".repeat(61)),
                format!("{}.{}", vec!["a".repeat(63); 3].join("."), "a".repeat(62)),
            ]
            .map(|name| is_host_name(&name)),
            wait_for(resolve("a!b.test.")),
        ),
        (
            [true, false, false, false, true, false, true, false],
            Some(Err(LookupError::NoName))
        ),
        "a name of letters, digits, '-', and '_' in labels of 1 to 63 bytes, at most 255 bytes \
         on the wire, not starting with '-', must be asked, and any other answer \
         name-unresolvable at once, as glibc's res_hnok judges"
    );
}

#[test]
fn a_config_holding_a_byte_no_encoding_spells_still_reads() {
    let path = std::env::temp_dir().join(format!("kobako-hosts-{}", std::process::id()));
    std::fs::write(&path, b"# caf\xe9\n10.0.0.9 app.test\n").unwrap();
    let hosts = read_config(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        hosts_answer_of(&hosts, "app.test"),
        Some(vec!["10.0.0.9".parse().unwrap()]),
        "/etc/hosts holding a byte no encoding spells must still answer its other lines, as \
         glibc reads it as bytes"
    );
}

#[test]
fn a_child_forked_on_the_drawing_thread_draws_query_ids_of_its_own() {
    draw_id();
    let mut ends = [0; 2];
    // SAFETY: a pipe into two descriptors this test owns.
    assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0, "a pipe opens");
    // SAFETY: the child only draws, writes, and exits, never returning to
    // the harness.
    let child = unsafe { libc::fork() };
    if child == 0 {
        let code = match std::panic::catch_unwind(|| -> [u16; 4] {
            std::array::from_fn(|_| draw_id())
        }) {
            // SAFETY: writing IDs this child owns to its pipe.
            Ok(ids) => unsafe {
                i32::from(
                    usize::try_from(libc::write(ends[1], ids.as_ptr().cast(), size_of_val(&ids)))
                        != Ok(size_of_val(&ids)),
                )
            },
            Err(_) => 1,
        };
        // SAFETY: the child ends here.
        unsafe { libc::_exit(code) };
    }
    let parent_ids: [u16; 4] = std::array::from_fn(|_| draw_id());
    let mut child_ids = [0u16; 4];
    let mut status = 0;
    // SAFETY: reading into a buffer this test owns, then reaping the child.
    let read = unsafe {
        libc::close(ends[1]);
        let read = libc::read(
            ends[0],
            child_ids.as_mut_ptr().cast(),
            size_of_val(&child_ids),
        );
        libc::close(ends[0]);
        libc::waitpid(child, &mut status, 0);
        read
    };
    assert_eq!(
        (
            usize::try_from(read).ok(),
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
        ),
        (Some(size_of_val(&child_ids)), true),
        "a forked child must draw and send its query IDs"
    );
    assert_ne!(
        child_ids, parent_ids,
        "a child forked on the thread that drew query IDs must draw IDs of its own, so workers \
         forked from one server never send the same sequence"
    );
}
