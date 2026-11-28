//! Widget trait shared by all UI elements.

use crate::buffer::{Buffer, Rect};

pub trait Widget {
    fn render(&self, buffer: &mut Buffer, area: Rect);
}
