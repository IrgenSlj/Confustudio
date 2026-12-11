//! Model checks of every interleaving. Run with
//! `RUSTFLAGS="--cfg loom" cargo test -p confu-rt --release --test loom`.
#![cfg(loom)]

use confu_rt::{latest, params, pool, ring};
use loom::thread;

#[test]
fn ring_delivers_in_order() {
    loom::model(|| {
        let (mut tx, mut rx) = ring::channel::<u32>(2);
        let producer = thread::spawn(move || {
            for i in 0..3 {
                let mut v = i;
                while let Err(back) = tx.push(v) {
                    v = back;
                    thread::yield_now();
                }
            }
        });
        let mut next = 0;
        while next < 3 {
            match rx.pop() {
                Some(v) => {
                    assert_eq!(v, next);
                    next += 1;
                }
                None => thread::yield_now(),
            }
        }
        producer.join().unwrap();
    });
}

#[test]
fn ring_drops_leftovers_once() {
    loom::model(|| {
        let item = loom::sync::Arc::new(());
        let (mut tx, rx) = ring::channel(2);
        tx.push(item.clone()).unwrap();
        let t = thread::spawn(move || drop(rx));
        drop(tx);
        t.join().unwrap();
        assert_eq!(loom::sync::Arc::strong_count(&item), 1);
    });
}

#[test]
fn latest_value_is_whole_and_monotonic() {
    loom::model(|| {
        let (mut w, mut r) = latest::channel([0u32; 2]);
        let writer = thread::spawn(move || {
            w.publish([1, 1]);
            w.publish([2, 2]);
        });
        let mut last = 0;
        for _ in 0..3 {
            let v = r.read(|v| *v);
            assert_eq!(v[0], v[1]);
            assert!(v[0] >= last);
            last = v[0];
        }
        writer.join().unwrap();
        assert_eq!(r.read(|v| *v), [2, 2]);
    });
}

#[test]
fn params_never_lose_the_last_set() {
    loom::model(|| {
        let (tx, mut rx) = params::channel(2);
        let setter = thread::spawn(move || {
            tx.set(1, 1.0);
            tx.set(1, 2.0);
        });
        let mut seen = 0.0;
        rx.drain(|i, v| {
            assert_eq!(i, 1);
            seen = v;
        });
        setter.join().unwrap();
        rx.drain(|_, v| seen = v);
        assert_eq!(seen, 2.0);
    });
}

#[test]
fn pool_chunks_round_trip() {
    loom::model(|| {
        let (mut lend, mut collect) = pool::pool::<u8>(1, 2);
        let writer = thread::spawn(move || {
            let mut got = Vec::new();
            while got.len() < 2 {
                match collect.take() {
                    Some(chunk) => {
                        got.extend_from_slice(chunk.as_slice());
                        collect.recycle(chunk);
                    }
                    None => thread::yield_now(),
                }
            }
            got
        });
        assert_eq!(lend.write(&[7, 8]), 2);
        assert_eq!(writer.join().unwrap(), [7, 8]);
    });
}
