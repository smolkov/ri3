//! The blocks on the right of the bar. Clock, battery and command each
//! run on their own thread and send what to show; a block that is slow
//! never holds up another one or the bar. Network and volume show what
//! the Wi-Fi and sound backends report.

mod battery;
mod clock;
mod command;
pub mod network;
pub mod volume;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use ri3_core::config::Block;

/// How a block is drawn (`spec/theme.md`): `text`, `warning`, `urgent`
/// or `text-muted`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Normal,
    Warning,
    Critical,
    Muted,
}

/// What one block shows. `None` in place of it hides the block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    pub level: Level,
}

impl Output {
    pub fn normal(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: Level::Normal,
        }
    }
}

/// An update: block number in `[bar] blocks`, and what it shows now.
pub type Update = (usize, Option<Output>);

/// Updates for `blocks`, until the stream is dropped. iced restarts it
/// when the block list changes.
#[allow(clippy::ptr_arg)] // `Subscription::run_with` passes `&Vec`.
pub fn stream(blocks: &Vec<Block>) -> impl Stream<Item = Update> + use<> {
    let blocks = blocks.clone();
    iced::stream::channel(16, async move |mut out| {
        let (tx, rx) = channel::<Update>();
        for (i, block) in blocks.into_iter().enumerate() {
            let tx = tx.clone();
            std::thread::spawn(move || run(i, &block, &tx));
        }
        drop(tx);
        // Hand updates over from the threads. `recv` blocks, so it runs
        // on a thread of its own and comes back through a channel.
        let (atx, mut arx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || forward(&rx, &atx));
        while let Some(update) = iced::futures::StreamExt::next(&mut arx).await {
            if out.send(update).await.is_err() {
                break;
            }
        }
    })
}

fn forward(rx: &Receiver<Update>, tx: &iced::futures::channel::mpsc::UnboundedSender<Update>) {
    while let Ok(update) = rx.recv() {
        if tx.unbounded_send(update).is_err() {
            return;
        }
    }
}

/// One block's loop. It ends when the bar no longer listens.
fn run(i: usize, block: &Block, tx: &Sender<Update>) {
    loop {
        let (output, wait) = match block {
            Block::Clock { format } => clock::show(format),
            Block::Battery => battery::show(),
            Block::Command {
                command, interval, ..
            } => (command::show(command), Duration::from_secs(*interval)),
            // Shown from the backends' state.
            Block::Network | Block::Volume => return,
        };
        if tx.send((i, output)).is_err() {
            return;
        }
        std::thread::sleep(wait);
    }
}

/// Runs a block's `on-click` command, without waiting for it.
pub fn click(block: &Block) {
    if let Block::Command {
        on_click: Some(cmd),
        ..
    } = block
    {
        command::spawn(cmd);
    }
}
