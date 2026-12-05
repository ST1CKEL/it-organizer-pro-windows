//! Bounded UTF-8 frames. Never pass a partial oversized request to the backend.
use serde_json::Value;
use std::io::{self, BufRead, Write};
use zeroize::Zeroize;

// Matches the backend's native allowance; MCP keeps its own smaller limits.
pub(super) const MAX_FRAME_BYTES: usize = 56_000_000;

pub(super) fn write_frame(
    writer: &mut impl Write,
    request: &Value,
    maximum: usize,
) -> io::Result<()> {
    let mut line = request.to_string();
    let result = if line.len() >= maximum {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "request too large",
        ))
    } else {
        writeln!(writer, "{line}").and_then(|_| writer.flush())
    };
    line.zeroize();
    result
}

pub(super) fn read_frame(reader: &mut impl BufRead, maximum: usize) -> io::Result<Option<String>> {
    let mut frame = Vec::new();
    let result = (|| {
        loop {
            let buffered = reader.fill_buf()?;
            if buffered.is_empty() {
                if frame.is_empty() {
                    return Ok(None);
                }
                break;
            }
            let newline = buffered.iter().position(|byte| *byte == b'\n');
            let count = newline.map_or(buffered.len(), |index| index + 1);
            if count > maximum.saturating_sub(frame.len()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "response too large",
                ));
            }
            frame.extend_from_slice(&buffered[..count]);
            reader.consume(count);
            if newline.is_some() {
                break;
            }
        }
        match String::from_utf8(std::mem::take(&mut frame)) {
            Ok(line) => Ok(Some(line)),
            Err(error) => {
                error.into_bytes().zeroize();
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid UTF-8 response",
                ))
            }
        }
    })();
    frame.zeroize();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufReader, Cursor, Read};

    #[test]
    fn coalesced_lines_split_utf8_and_unterminated_final_frame() {
        let payload = "{\"name\":\"Grüße € 漢字 🔑\"}\r\n{\"id\":2}\n{\"id\":3}";
        let mut reader = BufReader::with_capacity(1, Cursor::new(payload.as_bytes()));
        let first = read_frame(&mut reader, 100).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&first).unwrap()["name"],
            "Grüße € 漢字 🔑"
        );
        assert_eq!(
            read_frame(&mut reader, 100).unwrap().unwrap(),
            "{\"id\":2}\n"
        );
        assert_eq!(read_frame(&mut reader, 100).unwrap().unwrap(), "{\"id\":3}");
        assert!(read_frame(&mut reader, 100).unwrap().is_none());
        let mut combined = Cursor::new(b"one\ntwo\n");
        assert_eq!(read_frame(&mut combined, 4).unwrap().unwrap(), "one\n");
        assert_eq!(read_frame(&mut combined, 4).unwrap().unwrap(), "two\n");
    }

    #[test]
    fn oversized_stream_is_rejected_before_reading_the_whole_message() {
        struct Counting {
            read: usize,
        }
        impl Read for Counting {
            fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
                into.fill(b'x');
                self.read += into.len();
                Ok(into.len())
            }
        }
        let mut reader = BufReader::with_capacity(32, Counting { read: 0 });
        assert_eq!(
            read_frame(&mut reader, 50).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(reader.get_ref().read, 64);
        assert!(read_frame(&mut Cursor::new([0xff, b'\n']), 2).is_err());
    }

    #[test]
    fn rejection_writes_no_partial_frame_and_allows_the_next_request() {
        let mut writer = Vec::new();
        assert_eq!(
            write_frame(&mut writer, &json!({"text":"x".repeat(100)}), 50)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(writer.is_empty());
        write_frame(&mut writer, &json!({"id":2}), 50).unwrap();
        assert_eq!(writer, b"{\"id\":2}\n");
    }
}
