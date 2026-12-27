//! Decoding of what strangers send. `yrs` recurses on nested values and
//! reserves memory from announced lengths: check both before it sees them.

use crate::room::RoomError;
use std::sync::Arc;
use yrs::{
    Any, ID, StateVector, Update,
    block::ClientID,
    encoding::read::{Cursor, Error, Read},
    sync::{AwarenessUpdate, Message, SyncMessage},
    updates::decoder::{Decode, Decoder, DecoderV1},
};

/// Editors send one message per frame.
const MAX_MESSAGES: usize = 16;
const MAX_DEPTH: usize = 32;

/// Kinds of content, in the low bits of a block header.
const NESTED_TYPE: u8 = 7;
const SUB_DOCUMENT: u8 = 9;

pub fn messages(frame: &[u8]) -> Result<Vec<Message>, RoomError> {
    read_messages(frame).map_err(|_| RoomError::BadUpdate)
}

pub fn update(bytes: &[u8]) -> Result<Update, RoomError> {
    counted(bytes)
        .and_then(|bytes| Update::decode(&mut Strict(DecoderV1::from(bytes))))
        .map_err(|_| RoomError::BadUpdate)
}

fn read_messages(frame: &[u8]) -> Result<Vec<Message>, Error> {
    let mut cursor = Cursor::new(frame);
    let mut messages = Vec::new();
    while cursor.has_content() {
        if messages.len() == MAX_MESSAGES {
            return Err(Error::UnexpectedValue);
        }
        messages.push(match cursor.read_var::<u8>()? {
            0 => {
                let step: u8 = cursor.read_var()?;
                let data = cursor.read_buf()?;
                Message::Sync(match step {
                    0 => SyncMessage::SyncStep1(StateVector::decode_v1(counted(data)?)?),
                    1 => SyncMessage::SyncStep2(data.into()),
                    2 => SyncMessage::Update(data.into()),
                    _ => return Err(Error::UnexpectedValue),
                })
            }
            1 => Message::Awareness(AwarenessUpdate::decode_v1(counted(cursor.read_buf()?)?)?),
            3 => Message::AwarenessQuery,
            tag => Message::Custom(tag, cursor.read_buf()?.into()),
        });
    }
    Ok(messages)
}

/// Rejects data announcing more entries than it has bytes.
fn counted(data: &[u8]) -> Result<&[u8], Error> {
    let entries: u32 = Cursor::new(data).read_var()?;
    if entries as usize > data.len() {
        return Err(Error::UnexpectedValue);
    }
    Ok(data)
}

/// Checks the value at the start of `data` without recursing.
fn check_value(data: &[u8]) -> Result<(), Error> {
    let mut cursor = Cursor::new(data);
    // For each open list or map: entries left, and whether they have keys.
    let mut open: Vec<(usize, bool)> = vec![(1, false)];
    while let Some((left, keyed)) = open.last_mut() {
        if *left == 0 {
            open.pop();
            continue;
        }
        *left -= 1;
        if *keyed {
            cursor.read_buf()?;
        }
        match cursor.read_u8()? {
            tag @ (117 | 118) => {
                let entries: usize = cursor.read_var()?;
                if entries > data.len() - cursor.next || open.len() > MAX_DEPTH {
                    return Err(Error::UnexpectedValue);
                }
                open.push((entries, tag == 118));
            }
            116 | 119 => drop(cursor.read_buf()?),
            122 | 123 => drop(cursor.read_exact(8)?),
            124 => drop(cursor.read_exact(4)?),
            125 => drop(cursor.read_var_signed::<i64>()?),
            120 | 121 | 126 | 127 => {}
            _ => return Err(Error::UnexpectedValue),
        }
    }
    Ok(())
}

/// Accepts text and plain values only. Boards need nothing else, and `yrs`
/// also recurses when it deletes shared types nested in one another.
struct Strict<'a>(DecoderV1<'a>);

impl Read for Strict<'_> {
    fn read_exact(&mut self, len: usize) -> Result<&[u8], Error> {
        self.0.read_exact(len)
    }
    fn read_u8(&mut self) -> Result<u8, Error> {
        self.0.read_u8()
    }
}

impl Decoder for Strict<'_> {
    fn read_info(&mut self) -> Result<u8, Error> {
        let info = self.0.read_info()?;
        if matches!(info & 0b1111, NESTED_TYPE | SUB_DOCUMENT) {
            return Err(Error::UnexpectedValue);
        }
        Ok(info)
    }
    fn read_any(&mut self) -> Result<Any, Error> {
        check_value(self.0.read_to_end()?)?;
        self.0.read_any()
    }

    fn reset_ds_cur_val(&mut self) {
        self.0.reset_ds_cur_val()
    }
    fn read_ds_clock(&mut self) -> Result<u32, Error> {
        self.0.read_ds_clock()
    }
    fn read_ds_len(&mut self) -> Result<u32, Error> {
        self.0.read_ds_len()
    }
    fn read_left_id(&mut self) -> Result<ID, Error> {
        self.0.read_left_id()
    }
    fn read_right_id(&mut self) -> Result<ID, Error> {
        self.0.read_right_id()
    }
    fn read_client(&mut self) -> Result<ClientID, Error> {
        self.0.read_client()
    }
    fn read_parent_info(&mut self) -> Result<bool, Error> {
        self.0.read_parent_info()
    }
    fn read_type_ref(&mut self) -> Result<u8, Error> {
        self.0.read_type_ref()
    }
    fn read_len(&mut self) -> Result<u32, Error> {
        self.0.read_len()
    }
    fn read_json(&mut self) -> Result<Any, Error> {
        self.0.read_json()
    }
    fn read_key(&mut self) -> Result<Arc<str>, Error> {
        self.0.read_key()
    }
    fn read_to_end(&mut self) -> Result<&[u8], Error> {
        self.0.read_to_end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{Doc, Map, MapPrelim, ReadTxn, Text, Transact, any};

    fn state(edit: impl FnOnce(&Doc)) -> Vec<u8> {
        let doc = Doc::new();
        edit(&doc);
        doc.transact().encode_state_as_update_v1(&StateVector::default())
    }

    fn nested(depth: usize) -> Vec<u8> {
        let mut value = Any::Null;
        for _ in 0..depth {
            value = Any::from(vec![value]);
        }
        state(|doc| drop(doc.get_or_insert_map("m").insert(&mut doc.transact_mut(), "k", value)))
    }

    #[test]
    fn accepts_text_and_plain_values() {
        let plain = state(|doc| {
            let (text, map) = (doc.get_or_insert_text("content"), doc.get_or_insert_map("people"));
            let mut txn = doc.transact_mut();
            text.insert(&mut txn, 0, "x été 🎉");
            text.remove_range(&mut txn, 0, 1);
            let value = any!({"a": [1, -2.5, 1e300, true, null, "x"], "b": {"c": {}}, "d": []});
            map.insert(&mut txn, "Zoé", value);
        });
        assert!(update(&plain).is_ok());
        assert!(update(&nested(MAX_DEPTH)).is_ok());
    }

    #[test]
    fn rejects_hostile_updates() {
        assert!(update(&nested(MAX_DEPTH + 1)).is_err());
        assert!(update(&[0xff, 0xff, 0xff, 0x7a]).is_err());
        // A map announcing 250 million entries.
        assert!(check_value(&[118, 0xff, 0xff, 0xff, 0x7a]).is_err());
        let shared = state(|doc| {
            let map = doc.get_or_insert_map("m");
            map.insert(&mut doc.transact_mut(), "k", MapPrelim::default());
        });
        assert!(Update::decode_v1(&shared).is_ok());
        assert!(update(&shared).is_err());
    }

    #[test]
    fn limits_messages_per_frame() {
        let ask = [0, 0, 1, 0];
        assert_eq!(messages(&ask.repeat(MAX_MESSAGES)).unwrap().len(), MAX_MESSAGES);
        assert!(messages(&ask.repeat(MAX_MESSAGES + 1)).is_err());
        for bomb in [&[0u8, 0, 4, 0xff, 0xff, 0xff, 0x7a][..], &[1, 4, 0xff, 0xff, 0xff, 0x7a]] {
            assert!(messages(bomb).is_err());
        }
    }
}
