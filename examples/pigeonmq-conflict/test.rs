use pigeonmq::{Envelope, Error, Queue};
use serde_json::{Value, json};
use std::time::Duration;

#[test]
fn conflicting_replay_preserves_the_stored_message() {
    let binding: Value = serde_json::from_str(include_str!("caac_pigeonmq_conflict.json")).unwrap();
    let input = &binding["input"];
    let mut queue = Queue::open(":memory:").unwrap();
    let mut envelope = Envelope {
        sender: "sender".into(),
        recipient: "recipient".into(),
        body: input["original_body"].as_str().unwrap().into(),
        correlation_id: None,
        in_reply_to: None,
        idempotency_key: Some("send-1".into()),
    };
    let original = queue.send(envelope.clone()).unwrap().message;

    envelope.body = input["replay_body"].as_str().unwrap().into();
    let outcome = match queue.send(envelope) {
        Err(Error::Conflict) => "Conflict",
        Err(_) => "other error",
        Ok(_) => "success",
    };

    let lease = Duration::from_secs(60);
    let delivery = queue.receive("recipient", lease).unwrap();
    let another_delivery = queue.receive("recipient", lease).unwrap().is_some();
    let observed = json!({
        "error": outcome,
        "before_body": original.envelope.body,
        "after_body": delivery.as_ref().map(|d| &d.message.envelope.body),
        "original_message_preserved": delivery.as_ref().is_some_and(|d| d.message == original),
        "another_delivery": another_delivery,
    });
    println!("CAAC_OBSERVATION {observed}");
    assert_eq!(outcome, "Conflict");
    assert_eq!(delivery.as_ref().map(|d| &d.message), Some(&original));
    assert!(!another_delivery);
}
