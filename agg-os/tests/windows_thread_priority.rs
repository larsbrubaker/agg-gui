//! `agg_os::windows::thread_priority`: a new thread's priority boost is on,
//! turning it off succeeds, and it then reads as off. Run on a thread of its
//! own, so the test harness's threads keep their boost.

#![cfg(all(windows, feature = "thread-priority"))]

use agg_os::windows::thread_priority::{disable_priority_boost, priority_boost_disabled};

#[test]
fn turning_off_the_boost_leaves_it_off() {
    std::thread::spawn(|| {
        assert!(
            !priority_boost_disabled().expect("read the boost"),
            "a new thread starts with its boost on"
        );
        disable_priority_boost().expect("turn off the priority boost");
        assert!(
            priority_boost_disabled().expect("read the boost again"),
            "the boost is still on"
        );
    })
    .join()
    .expect("the test thread panicked");
}
