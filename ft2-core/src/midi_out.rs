//! MIDI output event plumbing (docs/midi_out_design.md §3.1).
//!
//! The audio thread produces raw tracker-channel events into a fixed ring;
//! the GUI thread drains it per frame and applies the tracker→MIDI map
//! before sending. One producer (audio thread), one consumer (GUI thread);
//! the mutex critical sections are a single slot write/read with no
//! allocation, so the audio thread never blocks on anything but a nanosecond
//! hand-off. Overflow drops the oldest event.

/// Raw tracker-side MIDI event, pre-mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiOutEvent {
    /// Voice triggered on tracker channel `ch` with instrument `ins`,
    /// note `note` and the already-scaled velocity `vel` (1..=127).
    NoteOn { ch: u8, ins: u8, note: u8, vel: u8 },
    /// Voice keyed off on tracker channel `ch`.
    NoteOff { ch: u8, note: u8 },
    /// Tracker channel `ch` switched to instrument `ins` (program-change
    /// source on the drain side).
    InstrSet { ch: u8, ins: u8 },
    /// One 24 ppqn timing pulse (clock master, §9).
    Clock,
    /// Transport Start (FA).
    Start,
    /// Transport Stop (FC).
    Stop,
}

const SLOTS: usize = 512;

struct Inner {
    slots: [MidiOutEvent; SLOTS],
    head: usize,
    tail: usize,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            slots: const { [MidiOutEvent::Clock; SLOTS] },
            head: 0,
            tail: 0,
        }
    }
}

/// Single-producer single-consumer event ring (design §3.1).
#[derive(Default)]
pub struct MidiEventQueue {
    inner: std::sync::Mutex<Inner>,
}

impl MidiEventQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Producer side (audio thread). When full the oldest event is dropped,
    /// matching the design's overflow policy.
    pub fn push(&self, ev: MidiOutEvent) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let i = g.tail % SLOTS;
        g.slots[i] = ev;
        g.tail += 1;
        if g.tail - g.head > SLOTS {
            // overflow: advance head past the oldest unread slot
            g.head = g.tail - SLOTS;
        }
    }

    /// Consumer side (GUI thread).
    pub fn pop(&self) -> Option<MidiOutEvent> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.head == g.tail {
            return None;
        }
        let ev = g.slots[g.head % SLOTS];
        g.head += 1;
        Some(ev)
    }

    /// Pending event count (drain-loop budget / tests).
    pub fn len(&self) -> usize {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tail - g.head
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_roundtrips_and_drops_oldest_on_overflow() {
        let q = MidiEventQueue::new();
        for i in 0..10 {
            q.push(MidiOutEvent::NoteOn {
                ch: i as u8,
                ins: 1,
                note: 60,
                vel: 100,
            });
        }
        assert_eq!(q.len(), 10);
        assert_eq!(
            q.pop(),
            Some(MidiOutEvent::NoteOn {
                ch: 0,
                ins: 1,
                note: 60,
                vel: 100
            })
        );
        for _ in 0..SLOTS {
            q.push(MidiOutEvent::Stop);
        }
        // overflow policy: the oldest events are gone, the newest survive
        assert_eq!(q.len(), SLOTS);
        let mut last = None;
        while let Some(ev) = q.pop() {
            last = Some(ev);
        }
        assert_eq!(last, Some(MidiOutEvent::Stop));
    }
}
