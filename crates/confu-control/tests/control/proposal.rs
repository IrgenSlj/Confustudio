//! The local owner and a read-only assistant sharing one session.
use crate::server::{number, server};
use confu_control::{Caller, Code, Proposal, Scopes, Server};
use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::Project;

fn fields(json: &str) -> Vec<(String, Value)> {
    let Value::Object(params) = confu_json::parse(json).unwrap() else {
        panic!("object")
    };
    params
}

fn reader() -> Caller {
    Caller {
        actor: Actor::Client(1),
        name: "reader".into(),
        scopes: Scopes::READ,
    }
}

fn owner() -> Caller {
    Caller {
        actor: Actor::User,
        name: "owner".into(),
        scopes: Scopes::ALL,
    }
}

const EDIT: &str = r#"{"expectedRevision":0,"commands":[{"type":"setTempo","song":0,"tempo":107}],"label":"Pull back"}"#;

fn propose(server: &mut Server) -> Proposal {
    server
        .prepare_proposal(
            &reader(),
            &fields(EDIT),
            &fields(r#"{"frames":48000}"#),
            10.0..100.0,
        )
        .unwrap()
}

#[test]
fn proto_proposals_only_the_owner_can_keep_the_reviewed_tempo() {
    let mut s = server();
    let original = s.session().project().clone();
    let mut batch = fields(EDIT);
    let review = s
        .prepare_proposal(
            &reader(),
            &batch,
            &fields(r#"{"frames":48000}"#),
            10.0..100.0,
        )
        .unwrap();
    batch[1].1 = fields(&EDIT.replace("107", "153"))[1].1.clone();
    assert_eq!(review.after().songs()[0].tempo, 107.0);
    assert_eq!(review.before(), &original);
    for method in ["doc.batch", "doc.load", "doc.preset", "doc.execute"] {
        assert_eq!(
            s.call(&reader(), method, &batch, 12.0).unwrap_err().code,
            Code::Forbidden
        );
    }
    assert_eq!(
        s.call(&reader(), "doc.keep", &[], 12.0).unwrap_err().code,
        Code::UnknownMethod
    );
    let id = review.id().to_owned();
    assert_eq!(s.session().project(), &original);
    let value = review
        .keep(&mut s, &owner(), &reader(), &id, 14.0, |_| true)
        .unwrap();
    assert_eq!(number(&value, &["revision"]), 1.0);
    assert_eq!(s.session().project().songs()[0].tempo, 107.0);
    let log = s
        .call(&reader(), "doc.log", &fields(r#"{"since":0}"#), 15.0)
        .unwrap();
    assert!(log.to_string().contains("Pull back"));
    s.call(
        &owner(),
        "doc.undo",
        &fields(r#"{"expectedRevision":1}"#),
        16.0,
    )
    .unwrap();
    assert_eq!(s.session().project(), &original);
}

#[test]
fn proto_proposals_recheck_authority_lifetime_session_and_selection() {
    let mut s = server();
    let original = s.session().project().clone();
    let cancelled = propose(&mut s);
    let old_id = cancelled.id().to_owned();
    drop(cancelled);
    for (who, source, time, why) in [
        (
            Caller {
                actor: Actor::Client(7),
                ..owner()
            },
            reader(),
            12.0,
            Code::Forbidden,
        ),
        (
            Caller {
                scopes: Scopes::READ,
                ..owner()
            },
            reader(),
            12.0,
            Code::Forbidden,
        ),
        (
            owner(),
            Caller {
                actor: Actor::Client(2),
                ..reader()
            },
            12.0,
            Code::Forbidden,
        ),
        (
            owner(),
            Caller {
                scopes: Scopes::NONE,
                ..reader()
            },
            12.0,
            Code::Forbidden,
        ),
        (owner(), reader(), 100.0, Code::Disabled),
        (owner(), reader(), f64::NAN, Code::Disabled),
    ] {
        let review = propose(&mut s);
        let id = review.id().to_owned();
        assert_eq!(
            review
                .keep(&mut s, &who, &source, &id, time, |_| true)
                .unwrap_err()
                .code,
            why
        );
    }
    assert_eq!(
        propose(&mut s)
            .keep(&mut s, &owner(), &reader(), &old_id, 15.0, |_| true)
            .unwrap_err()
            .code,
        Code::NotFound
    );
    let review = propose(&mut s);
    let id = review.id().to_owned();
    let mut reopened = Server::new(
        Session::new(Project::factory()),
        "s2".into(),
        Box::new(|| "id".into()),
    );
    assert_eq!(
        review
            .keep(&mut reopened, &owner(), &reader(), &id, 15.0, |_| true)
            .unwrap_err()
            .code,
        Code::StaleSession
    );
    assert_eq!(reopened.session().rev(), 0);
    assert_eq!(s.session().project(), &original);
    let review = propose(&mut s);
    let id = review.id().to_owned();
    s.call(
        &owner(),
        "doc.batch",
        &fields(&EDIT.replace("107", "111")),
        12.0,
    )
    .unwrap();
    assert_eq!(
        review
            .keep(&mut s, &owner(), &reader(), &id, 15.0, |_| true)
            .unwrap_err()
            .code,
        Code::StaleRevision
    );
    assert_eq!(s.session().project().songs()[0].tempo, 111.0);
}

#[test]
fn proto_proposals_a_new_lease_or_missing_media_prevents_keep() {
    let mut s = server();
    let review = propose(&mut s);
    let id = review.id().to_owned();
    let tempo = s.session().project().songs()[0].tempo;
    let gesture = fields(&format!(
        r#"{{"gesture":{{"id":"tempo","phase":"begin"}},"expectedRevision":0,"command":{{"type":"setTempo","song":0,"tempo":{tempo}}}}}"#
    ));
    s.call(
        &Caller {
            actor: Actor::Client(3),
            ..owner()
        },
        "doc.execute",
        &gesture,
        11.0,
    )
    .unwrap();
    assert_eq!(s.session().rev(), 0);
    assert_eq!(
        review
            .keep(&mut s, &owner(), &reader(), &id, 15.0, |_| true)
            .unwrap_err()
            .code,
        Code::TargetHeld
    );

    let mut s = recorded_session();
    let review = propose(&mut s);
    let id = review.id().to_owned();
    assert_eq!(
        review
            .keep(&mut s, &owner(), &reader(), &id, 15.0, |r| r.hash
                == "b".repeat(64))
            .unwrap_err()
            .code,
        Code::Disabled
    );
    assert_eq!(s.session().rev(), 0);
}

#[test]
fn proto_proposals_reject_an_undone_revision_before_checking_media() {
    let mut s = recorded_session();
    let review = propose(&mut s);
    let id = review.id().to_owned();
    s.call(&owner(), "doc.batch", &fields(EDIT), 11.0).unwrap();
    s.call(
        &owner(),
        "doc.undo",
        &fields(r#"{"expectedRevision":1}"#),
        12.0,
    )
    .unwrap();
    assert_eq!(review.before(), s.session().project());
    let err = review
        .keep(&mut s, &owner(), &reader(), &id, 15.0, |_| {
            panic!("stale review touched media")
        })
        .unwrap_err();
    assert_eq!(err.code, Code::StaleRevision);
}

fn recorded_session() -> Server {
    let mut project = Project::factory();
    confu_song::Command::SetRecording {
        recording: 1,
        value: Some(confu_song::SampleRef {
            hash: "a".repeat(64),
            bytes: 4016,
            name: "take".into(),
        }),
    }
    .admit(&mut project)
    .unwrap();
    Server::new(
        Session::new(project),
        "media".into(),
        Box::new(|| "id".into()),
    )
}
