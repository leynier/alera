use std::collections::VecDeque;

/// How far into a trimmed tail to look for a line break before giving up and
/// cutting at a code point boundary instead.
const LINE_ALIGN_SCAN_BYTES: usize = 4 * 1024;

/// Largest piece kept as one allocation, and so the most memory that bytes
/// already past the limit can hold on to.
const CHUNK_MAX_BYTES: usize = 64 * 1024;

fn is_utf8_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

/// Bounded scrollback buffer retaining at most `max_bytes` of the most recent
/// PTY output, including drop-oldest trimming and the special case for a single
/// write larger than the cap.
///
/// An append costs what the new output costs, however much is retained: the
/// limit moves an offset into the oldest chunk instead of copying the rest of
/// it, and a restored history is split so that its memory is freed as new
/// output replaces it.
pub struct ScrollbackBuffer {
    chunks: VecDeque<Vec<u8>>,
    /// Bytes at the front of the oldest chunk that the limit already dropped.
    /// Always less than that chunk's length.
    dropped: usize,
    length: usize,
    max_bytes: usize,
}

impl ScrollbackBuffer {
    pub fn new(max_bytes: usize, initial: &[u8]) -> Self {
        let mut buffer = ScrollbackBuffer {
            chunks: VecDeque::new(),
            dropped: 0,
            length: 0,
            max_bytes,
        };
        if !initial.is_empty() {
            buffer.append(initial);
        }
        buffer
    }

    pub fn set_max_bytes(&mut self, value: usize) {
        self.max_bytes = value;
        self.trim_to_limit();
    }

    pub fn append(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        // A single write larger than the cap collapses the buffer to its tail.
        if data.len() >= self.max_bytes {
            self.chunks.clear();
            self.dropped = 0;
            self.length = 0;
            self.push(&data[data.len() - self.max_bytes..]);
            return;
        }
        self.push(data);
        self.trim_to_limit();
    }

    fn push(&mut self, data: &[u8]) {
        self.chunks
            .extend(data.chunks(CHUNK_MAX_BYTES).map(<[u8]>::to_vec));
        self.length += data.len();
    }

    /// The retained bytes, oldest first.
    fn retained(&self) -> impl Iterator<Item = &[u8]> {
        let mut dropped = self.dropped;
        self.chunks
            .iter()
            .map(move |chunk| &chunk[std::mem::take(&mut dropped)..])
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut output = Vec::with_capacity(self.length);
        for chunk in self.retained() {
            output.extend_from_slice(chunk);
        }
        output
    }

    /// The buffer from `start` on, without materialising what comes before.
    ///
    /// A resuming client usually missed a few kilobytes of a multi-megabyte
    /// buffer, so copying the whole thing to slice off the tail is the bulk of
    /// the cost of answering it.
    pub fn slice_from(&self, start: usize) -> Vec<u8> {
        if start >= self.length {
            return Vec::new();
        }
        let mut output = Vec::with_capacity(self.length - start);
        let mut skipped = 0;
        for chunk in self.retained() {
            if skipped + chunk.len() <= start {
                skipped += chunk.len();
                continue;
            }
            let offset = start.saturating_sub(skipped);
            output.extend_from_slice(&chunk[offset..]);
            skipped += chunk.len();
        }
        output
    }

    /// The last `max_bytes`, started at a line boundary when one is close by.
    ///
    /// Replaying more than the emulator will keep costs a VT parse per byte for
    /// history it drops on the floor. Cutting at a newline rather than mid-line
    /// also keeps a half-finished escape sequence out of the first row, since
    /// escapes almost never span one.
    pub fn tail(&self, max_bytes: usize) -> Vec<u8> {
        if self.length <= max_bytes {
            return self.to_bytes();
        }
        let bytes = self.slice_from(self.length - max_bytes);
        let start = match bytes
            .iter()
            .take(LINE_ALIGN_SCAN_BYTES)
            .position(|b| *b == b'\n')
        {
            Some(newline) => newline + 1,
            // No line break within reach, so settle for a code point boundary.
            None => bytes
                .iter()
                .position(|byte| !is_utf8_continuation(*byte))
                .unwrap_or(bytes.len()),
        };
        bytes[start..].to_vec()
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.length
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    fn trim_to_limit(&mut self) {
        while self.length > self.max_bytes {
            let excess = self.length - self.max_bytes;
            let Some(first) = self.chunks.front() else {
                break;
            };
            let kept = first.len() - self.dropped;
            if kept > excess {
                self.dropped += excess;
                self.length -= excess;
                break;
            }
            self.chunks.pop_front();
            self.dropped = 0;
            self.length -= kept;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_under_limit() {
        let mut buffer = ScrollbackBuffer::new(100, &[]);
        buffer.append(b"hello ");
        buffer.append(b"world");
        assert_eq!(buffer.to_bytes(), b"hello world");
        assert_eq!(buffer.len(), 11);
    }

    #[test]
    fn drops_oldest_chunks_over_limit() {
        let mut buffer = ScrollbackBuffer::new(5, &[]);
        buffer.append(b"abc");
        buffer.append(b"de");
        buffer.append(b"fg");
        // Keeps the most recent 5 bytes ("cdefg").
        assert_eq!(buffer.to_bytes(), b"cdefg");
        assert_eq!(buffer.len(), 5);
    }

    #[test]
    fn trims_partial_leading_chunk() {
        let mut buffer = ScrollbackBuffer::new(4, &[]);
        buffer.append(b"abcd");
        buffer.append(b"ef");
        // "abcd" + "ef" -> trim 2 from the front of "abcd" -> "cdef".
        assert_eq!(buffer.to_bytes(), b"cdef");
        assert_eq!(buffer.len(), 4);
    }

    #[test]
    fn single_chunk_larger_than_cap_keeps_tail() {
        let mut buffer = ScrollbackBuffer::new(3, &[]);
        buffer.append(b"abcdefg");
        assert_eq!(buffer.to_bytes(), b"efg");
        assert_eq!(buffer.len(), 3);
    }

    #[test]
    fn shrinking_max_bytes_trims_immediately() {
        let mut buffer = ScrollbackBuffer::new(10, &[]);
        buffer.append(b"abcdefgh");
        buffer.set_max_bytes(3);
        assert_eq!(buffer.to_bytes(), b"fgh");
        assert_eq!(buffer.len(), 3);
    }

    #[test]
    fn seeds_from_initial_buffer() {
        let buffer = ScrollbackBuffer::new(4, b"abcdef");
        assert_eq!(buffer.to_bytes(), b"cdef");
    }

    #[test]
    fn tail_cuts_at_a_line_break_when_one_is_in_reach() {
        let mut buffer = ScrollbackBuffer::new(100, &[]);
        buffer.append(b"first line\nsecond line\nthird line");
        assert_eq!(buffer.tail(1000), b"first line\nsecond line\nthird line");
        assert_eq!(buffer.tail(20), b"third line");
    }

    #[test]
    fn tail_without_a_line_break_stops_at_a_code_point_boundary() {
        let mut buffer = ScrollbackBuffer::new(100, &[]);
        buffer.append("aéb".as_bytes());
        // Four bytes: a, then the two of é, then b. A two-byte tail would start
        // on é's continuation byte, so é is dropped whole rather than mangled.
        assert_eq!(buffer.tail(2), b"b");
        assert_eq!(buffer.tail(3), "éb".as_bytes());
    }

    #[test]
    fn slices_from_an_offset_across_chunks() {
        let mut buffer = ScrollbackBuffer::new(100, &[]);
        buffer.append(b"abc");
        buffer.append(b"de");
        buffer.append(b"fgh");
        assert_eq!(buffer.slice_from(0), b"abcdefgh");
        assert_eq!(buffer.slice_from(3), b"defgh");
        assert_eq!(buffer.slice_from(4), b"efgh");
        assert_eq!(buffer.slice_from(8), b"");
        assert_eq!(buffer.slice_from(99), b"");
    }

    /// The cost of an append is what it copies, so everything retained must
    /// stay in the allocations it was in, and those must hold little more than
    /// what is retained.
    #[test]
    fn appending_to_a_full_buffer_never_copies_what_it_keeps() {
        let addresses = |buffer: &ScrollbackBuffer| -> Vec<*const u8> {
            buffer.chunks.iter().map(|chunk| chunk.as_ptr()).collect()
        };
        let limit = 4 * CHUNK_MAX_BYTES;
        let history: Vec<u8> = (0..limit + 5_000).map(|at| at as u8).collect();
        let restored = ScrollbackBuffer::new(limit, &history);
        let mut collapsed = ScrollbackBuffer::new(limit, b"older output");
        collapsed.append(&history);
        for mut buffer in [restored, collapsed] {
            for size in (1..=600).chain([CHUNK_MAX_BYTES, 2 * CHUNK_MAX_BYTES + 1]) {
                let before = addresses(&buffer);
                buffer.append(&vec![b'x'; size]);
                let after = addresses(&buffer);
                let kept = after.len() - size.div_ceil(CHUNK_MAX_BYTES);
                assert_eq!(after[..kept], before[before.len() - kept..]);
                assert_eq!(buffer.len(), limit);
                let held: usize = buffer.chunks.iter().map(Vec::capacity).sum();
                assert!(held < limit + CHUNK_MAX_BYTES, "{held} bytes held");
            }
        }
    }

    /// Any mix of writes and limits reads back as the newest bytes that fit.
    #[test]
    fn retains_exactly_the_newest_bytes_after_any_mix_of_operations() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        let size = |random: &mut dyn FnMut(usize) -> usize| {
            let below = [2, 9, 300, CHUNK_MAX_BYTES + 2, 3 * CHUNK_MAX_BYTES][random(5)];
            random(below)
        };
        let mut next = 0_u8;
        for _ in 0..150 {
            let mut bytes = |count: usize| -> Vec<u8> {
                (0..count)
                    .map(|_| {
                        next = next.wrapping_mul(5).wrapping_add(1);
                        next
                    })
                    .collect()
            };
            let mut limit = size(&mut random);
            let mut expected = bytes(size(&mut random));
            let mut buffer = ScrollbackBuffer::new(limit, &expected);
            expected.drain(..expected.len().saturating_sub(limit));
            for _ in 0..20 {
                if random(5) == 0 {
                    limit = size(&mut random);
                    buffer.set_max_bytes(limit);
                } else {
                    let data = bytes(size(&mut random));
                    buffer.append(&data);
                    expected.extend_from_slice(&data);
                }
                expected.drain(..expected.len().saturating_sub(limit));
                assert_eq!(buffer.len(), expected.len());
                assert!(buffer.to_bytes() == expected);
                let start = random(expected.len() + 2);
                let wanted = expected.get(start..).unwrap_or_default();
                assert!(buffer.slice_from(start) == wanted);
            }
        }
    }
}
