//! Leaves the cursor of the terminal on what is chosen, although nobody sees it.
//!
//! A screen reader reads the line with the cursor after an arrow key, also with a
//! hidden one. Without this it stays wherever the last change was drawn, which after
//! `Up` is the row that was left.

use std::cell::Cell;
use std::rc::Rc;

use ratatui::backend::{Backend, ClearType, WindowSize};
use ratatui::buffer;
use ratatui::layout::{Position, Size};

/// A backend that puts the cursor in its place before it hides it.
#[derive(Debug)]
pub struct Parked<B> {
    inner: B,
    place: Rc<Cell<Option<Position>>>,
}

impl<B> Parked<B> {
    pub fn new(inner: B) -> Self {
        Self {
            inner,
            place: Rc::default(),
        }
    }

    /// Where the cursor goes when the next frame hides it. Without a place it stays.
    pub fn place(&self) -> Rc<Cell<Option<Position>>> {
        self.place.clone()
    }

    #[cfg(test)]
    pub fn inner(&mut self) -> &mut B {
        &mut self.inner
    }
}

impl<B: Backend> Backend for Parked<B> {
    type Error = B::Error;

    fn hide_cursor(&mut self) -> Result<(), B::Error> {
        // First, because this is what sends the frame. A screen reader that hears of
        // the frame alone would read the wrong line.
        if let Some(place) = self.place.get() {
            self.inner.set_cursor_position(place)?;
        }
        self.inner.hide_cursor()
    }

    fn draw<'a, I>(&mut self, content: I) -> Result<(), B::Error>
    where
        I: Iterator<Item = (u16, u16, &'a buffer::Cell)>,
    {
        self.inner.draw(content)
    }

    fn append_lines(&mut self, count: u16) -> Result<(), B::Error> {
        self.inner.append_lines(count)
    }

    fn show_cursor(&mut self) -> Result<(), B::Error> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, B::Error> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, place: P) -> Result<(), B::Error> {
        self.inner.set_cursor_position(place)
    }

    fn clear(&mut self) -> Result<(), B::Error> {
        self.inner.clear()
    }

    fn clear_region(&mut self, region: ClearType) -> Result<(), B::Error> {
        self.inner.clear_region(region)
    }

    fn size(&self) -> Result<Size, B::Error> {
        self.inner.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, B::Error> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> Result<(), B::Error> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Write};

    use ratatui::Terminal;
    use ratatui::backend::CrosstermBackend;
    use ratatui::layout::Rect;
    use ratatui::{TerminalOptions, Viewport};

    use super::*;

    /// Everything between two flushes, as one text.
    #[derive(Clone, Default)]
    struct Sent(Rc<std::cell::RefCell<Vec<Vec<u8>>>>);

    impl Write for Sent {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut parts = self.0.borrow_mut();
            if parts.is_empty() {
                parts.push(Vec::new());
            }
            parts.last_mut().expect("a part").extend(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.borrow_mut().push(Vec::new());
            Ok(())
        }
    }

    /// What a frame sends that writes "text", with a place for the hidden cursor and
    /// one for a visible one.
    fn sent(hidden: Option<Position>, visible: Option<Position>) -> Vec<String> {
        let sent = Sent::default();
        let backend = Parked::new(CrosstermBackend::new(sent.clone()));
        backend.place().set(hidden);
        let viewport = Viewport::Fixed(Rect::new(0, 0, 10, 5));
        let mut terminal =
            Terminal::with_options(backend, TerminalOptions { viewport }).expect("a terminal");
        let frame = terminal.draw(|frame| {
            frame.render_widget("text", Rect::new(0, 4, 4, 1));
            if let Some(place) = visible {
                frame.set_cursor_position(place);
            }
        });
        frame.expect("a frame");
        // Dropping it would write more.
        std::mem::forget(terminal);
        let parts = sent.0.borrow();
        let text = |part: &Vec<u8>| String::from_utf8(part.clone()).expect("text");
        parts.iter().map(text).collect()
    }

    #[test]
    fn the_hidden_cursor_comes_with_the_frame() {
        let sent = sent(Some(Position::new(1, 2)), None);

        assert!(sent[0].contains("text"), "{sent:?}");
        assert!(sent[0].ends_with("\x1b[3;2H"), "{sent:?}");
        assert!(sent.concat().ends_with("\x1b[?25l"), "{sent:?}");
    }

    #[test]
    fn a_visible_cursor_stays_where_it_belongs() {
        let sent = sent(Some(Position::new(1, 2)), Some(Position::new(5, 0))).concat();

        assert!(sent.ends_with("\x1b[1;6H"), "{sent:?}");
        assert!(!sent.contains("\x1b[3;2H"), "{sent:?}");
    }

    #[test]
    fn without_a_place_the_cursor_stays_where_it_is() {
        let sent = sent(None, None).concat();

        assert_eq!(sent.matches('H').count(), 1, "{sent:?}");
    }
}
