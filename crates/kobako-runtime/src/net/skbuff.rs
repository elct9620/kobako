//! The bytes a stream holds, as Linux's `sk_buff_head` chains a socket's
//! buffers: each is sized to what it holds and freed once wholly read, and a
//! small push joins the last one.

use std::collections::VecDeque;

/// The most a buffer holds once a push joined it, so any two neighbours hold
/// more than this between them and the queue spends little beside its bytes,
/// however small the pushes.
const MAX_JOINED_BUFFER: usize = 4096;

/// A stream's queued bytes, oldest first.
#[derive(Default)]
pub(crate) struct SkBuffHead {
    buffers: VecDeque<Vec<u8>>,
    /// How much of the oldest buffer was read already.
    offset: usize,
    len: usize,
}

impl SkBuffHead {
    /// The bytes it holds unread.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Queue `bytes`, in the last buffer where they fit, as `tcp_sendmsg`
    /// fills the tail `sk_buff` before it allocates another.
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        if !self.join(bytes) {
            self.link(bytes.to_vec());
        }
    }

    /// Queue `buffer` as it is unless its bytes fit the last one, as
    /// `tcp_queue_rcv` links an `sk_buff` it could not coalesce.
    pub(crate) fn push_buffer(&mut self, buffer: Vec<u8>) {
        if !self.join(&buffer) {
            self.link(buffer);
        }
    }

    /// Copy `bytes` onto the last buffer, answering whether they fit it. The
    /// buffer grows by no more than they take, so it stays sized to what it
    /// holds.
    fn join(&mut self, bytes: &[u8]) -> bool {
        let Some(last) = self
            .buffers
            .back_mut()
            .filter(|last| last.len() + bytes.len() <= MAX_JOINED_BUFFER)
        else {
            return bytes.is_empty();
        };
        last.reserve_exact(bytes.len());
        last.extend_from_slice(bytes);
        self.len += bytes.len();
        true
    }

    fn link(&mut self, buffer: Vec<u8>) {
        self.len += buffer.len();
        self.buffers.push_back(buffer);
    }

    /// The oldest unread bytes, as one slice.
    pub(crate) fn front(&self) -> &[u8] {
        self.buffers
            .front()
            .map_or(&[], |buffer| &buffer[self.offset..])
    }

    /// Mark `n` of the oldest bytes read, freeing each buffer wholly read.
    pub(crate) fn advance(&mut self, mut n: usize) {
        n = n.min(self.len);
        self.len -= n;
        while n > 0 {
            let Some(buffer) = self.buffers.front() else {
                break;
            };
            let left = buffer.len() - self.offset;
            if n < left {
                self.offset += n;
                return;
            }
            n -= left;
            self.buffers.pop_front();
            self.offset = 0;
        }
    }

    /// Copy the oldest bytes into `buf`, as many as fit, and free what was
    /// wholly read; answers how many it copied.
    pub(crate) fn read_into(&mut self, buf: &mut [u8]) -> usize {
        let mut copied = 0;
        while copied < buf.len() && !self.is_empty() {
            let front = self.front();
            let n = front.len().min(buf.len() - copied);
            buf[copied..copied + n].copy_from_slice(&front[..n]);
            copied += n;
            self.advance(n);
        }
        copied
    }

    /// Free every buffer, as `__skb_queue_purge` does.
    pub(crate) fn purge(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_answers_its_bytes_in_order_and_frees_each_buffer_wholly_read() {
        let mut queue = SkBuffHead::default();
        let bytes: Vec<u8> = (0..=250).cycle().take(10_000).collect();
        queue.push(&bytes[..5000]);
        queue.push(&bytes[5000..]);
        let mut buf = [0; 7000];
        let copied = queue.read_into(&mut buf);
        assert_eq!(
            (
                &buf[..copied],
                queue.len(),
                queue.buffers.len(),
                queue.front()
            ),
            (&bytes[..7000], 3000, 1, &bytes[7000..]),
            "a queue of two 5000-byte buffers read 7000 bytes into must answer them in order, \
             keep only the buffer still partly unread, and answer its rest first"
        );
    }

    #[test]
    fn a_queue_of_small_pushes_spends_little_beside_its_bytes() {
        let bytes: Vec<u8> = (0..=250).cycle().take(64 * 1024).collect();
        let spent_by = |push: fn(&mut SkBuffHead, &[u8]), sizes: &[usize]| {
            let mut queue = SkBuffHead::default();
            let mut rest = &bytes[..];
            for &size in sizes.iter().cycle() {
                if rest.is_empty() {
                    break;
                }
                let (taken, left) = rest.split_at(size.min(rest.len()));
                push(&mut queue, taken);
                rest = left;
            }
            let spent = queue
                .buffers
                .iter()
                .map(|buffer| buffer.capacity() + size_of::<Vec<u8>>())
                .sum::<usize>();
            let mut read = vec![0; bytes.len()];
            let whole = queue.read_into(&mut read) == bytes.len() && read == bytes;
            (whole, spent)
        };
        let linked: fn(&mut SkBuffHead, &[u8]) = |queue, bytes| queue.push_buffer(bytes.to_vec());
        let spent = [
            spent_by(SkBuffHead::push, &[1]),
            spent_by(SkBuffHead::push, &[1, MAX_JOINED_BUFFER]),
            spent_by(SkBuffHead::push, &[3, 2100]),
            spent_by(linked, &[1]),
        ];
        assert!(
            spent
                .iter()
                .all(|&(whole, spent)| whole && spent < bytes.len() + 4096),
            "64 KiB queued a byte at a time, or a few bytes between larger pushes, must read \
             back whole and in order and spend under 4 KiB beside its bytes; got {spent:?}"
        );
    }
}
