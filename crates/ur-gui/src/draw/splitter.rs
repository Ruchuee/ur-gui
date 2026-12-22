//! Drawing in one order and rendering in another.
//!
//! Ported from `imgui_draw.cpp`, "ImDrawListSplitter".

use super::DrawList;
use super::list::DrawCmd;
use crate::math::Rect;

#[derive(Debug, Default)]
struct Channel {
    commands: Vec<DrawCmd>,
    indices: Vec<u16>,
}

/// Holds the commands and indices of the channels that are not being drawn into. Vertices
/// all go to the draw list directly.
///
/// The current channel's contents are in the draw list, and its slot here holds buffers
/// nobody looks at.
#[derive(Debug, Default)]
pub(crate) struct Splitter {
    current: usize,
    count: usize,
    /// Never shrinks, to keep the buffers for the next use.
    channels: Vec<Channel>,
}

impl Splitter {
    /// Splits off `count` channels. What the list already has becomes part of channel 0,
    /// which is also the current one.
    pub fn split(&mut self, list: &mut DrawList, count: usize) {
        list.sync();
        self.current = 0;
        self.count = count.max(1);
        if self.channels.len() < self.count {
            self.channels.resize_with(self.count, Channel::default);
        }
        for channel in &mut self.channels[..self.count] {
            channel.commands.clear();
            channel.indices.clear();
        }
    }

    /// # Panics
    ///
    /// If there is no such channel.
    pub fn set_current(&mut self, list: &mut DrawList, index: usize) {
        assert!(index < self.count, "channel {index} of {}", self.count);
        if index != self.current {
            list.sync();
            self.swap(list);
            self.current = index;
            self.swap(list);
        }
        // The clip rectangle or texture may have changed since the channel was last used.
        list.on_changed_header();
    }

    /// Exchanges the list's buffers with those in the current channel's slot.
    fn swap(&mut self, list: &mut DrawList) {
        let channel = &mut self.channels[self.current];
        std::mem::swap(&mut channel.commands, &mut list.buffers.commands);
        std::mem::swap(&mut channel.indices, &mut list.buffers.indices);
    }

    /// How many channels there are.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The clip rectangle of everything in a channel, if it all fits into one draw call. The
    /// channel must not be the current one, and nothing more can be drawn into it after this.
    pub fn only_clip_rect(&mut self, index: usize) -> Option<Rect> {
        debug_assert_ne!(index, self.current);
        let commands = &mut self.channels[index].commands;
        commands.pop_if(|cmd| cmd.index_count == 0 && cmd.callback.is_none());
        match commands.as_slice() {
            [cmd] if cmd.callback.is_none() => Some(cmd.clip_rect),
            _ => None,
        }
    }

    /// Changes the clip rectangle of a channel that has [only one](Self::only_clip_rect).
    pub fn set_only_clip_rect(&mut self, index: usize, rect: Rect) {
        if let Some(cmd) = self.channels[index].commands.first_mut() {
            cmd.clip_rect = rect;
        }
    }

    /// Appends all channels to channel 0, in order.
    pub fn merge(&mut self, list: &mut DrawList) {
        self.merge_in_order(list, 1..self.count);
    }

    /// Appends the channels in `order` to channel 0, which has to be all of the others.
    pub fn merge_in_order(&mut self, list: &mut DrawList, order: impl IntoIterator<Item = usize>) {
        self.set_current(list, 0);
        list.pop_unused_cmd();
        for index in order {
            let channel = &mut self.channels[index];
            let mut first_index = list.buffers.indices.len() as u32;
            for (i, mut cmd) in channel.commands.drain(..).enumerate() {
                if cmd.index_count == 0 && cmd.callback.is_none() {
                    continue;
                }
                cmd.first_index = first_index;
                first_index += cmd.index_count;
                // Within a channel this was already done, except where a new command was
                // asked for.
                if i == 0
                    && cmd.callback.is_none()
                    && let Some(last) = list.buffers.commands.last_mut()
                    && last.can_merge(cmd.header())
                {
                    last.index_count += cmd.index_count;
                } else {
                    list.buffers.commands.push(cmd);
                }
            }
            list.buffers.indices.append(&mut channel.indices);
        }
        // Restore the invariant that a command without callback comes last.
        if list
            .buffers
            .commands
            .last()
            .is_none_or(|cmd| cmd.callback.is_some())
        {
            list.push_cmd();
        } else {
            list.on_changed_header();
        }
        self.count = 0;
    }
}
