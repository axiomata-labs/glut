//! Images drawn by the terminal itself (T46b/c): the kitty graphics protocol (Ghostty, kitty,
//! WezTerm) and iTerm2's inline images. ratatui knows no images, so a picture's cells are left blank and carry a mark —
//! an underline colour standing for the picture and an ink standing for the row of it — that the frame's buffer gives
//! up after each draw ([`take`]), as the links' marks do. Where a picture's marks still stand the rows of it that do
//! are placed ([`Screen::show`]), so one scrolled partly away or half under a list shows what is left of it.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crossterm::{cursor, queue, style};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use crate::diagrams::Sheet;

/// The protocol a terminal draws images with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// kitty's graphics protocol: an image sent once, placed by its number.
    Kitty,
    /// iTerm2's inline images: an image written into its cells each time it is placed.
    Iterm,
}

/// The protocol of this terminal, as it names itself; `None`: it draws none Glut knows.
pub fn protocol() -> Option<Protocol> {
    let program = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_lowercase();
    let term = std::env::var("TERM").unwrap_or_default().to_lowercase();
    if program == "iterm.app" {
        Some(Protocol::Iterm)
    } else if matches!(program.as_str(), "ghostty" | "wezterm")
        || term.contains("kitty")
        || term.contains("ghostty")
    {
        Some(Protocol::Kitty)
    } else {
        None
    }
}

/// The red of a picture's mark: no other underline colour of Glut's is this one (the links' are colour numbers).
const MARK_RED: u8 = 0xFE;
/// The most pictures one run of Glut marks: a mark's number is two bytes.
const MOST: usize = 65_535;
/// A cell's size in pixels where the terminal does not tell it: a Retina screen's is about 16 × 34 device pixels. A
/// picture is sent as large as its cells: sent at less, it is drawn larger than it is and blurs (a receipt's print
/// could not be read).
const CELL: Cell = Cell {
    width: 20,
    height: 40,
};
/// The rows of a terminal that does not tell them.
const ROWS: u16 = 40;
/// The most bytes of base64 in one kitty escape.
const CHUNK: usize = 4096;

/// A cell's size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cell {
    pub width: u16,
    pub height: u16,
}

/// A cell of this terminal and the rows it has, as [`measure`] found them last.
static MEASURED: Mutex<(Cell, u16)> = Mutex::new((CELL, ROWS));

/// How large a cell is, in pixels, and how many rows the terminal has.
pub fn measured() -> (Cell, u16) {
    *MEASURED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks the terminal how large its cells are and how many rows it has; whether that is news.
pub fn measure() -> bool {
    let now = crossterm::terminal::window_size().map_or((CELL, ROWS), |size| {
        let cell = Cell {
            width: size.width.checked_div(size.columns).unwrap_or(0),
            height: size.height.checked_div(size.rows).unwrap_or(0),
        };
        // Many tell no pixels.
        let told = cell.width > 0 && cell.height > 0;
        (if told { cell } else { CELL }, size.rows)
    });
    let mut measured = MEASURED.lock().unwrap_or_else(PoisonError::into_inner);
    std::mem::replace(&mut *measured, now) != now
}

/// The most bytes of pixels kitty is left to keep: past a limit of its own (320 MB in kitty and Ghostty) it would drop
/// images that Glut takes for sent.
const MOST_SENT: usize = 200 * 1024 * 1024;

/// What a picture shows.
#[derive(Debug, Clone)]
enum Shows {
    /// A kept image, read as it is first sent.
    File(glut::images::Image),
    /// A drawing: none any more once nobody keeps it (the theme changed, or its plugin).
    Sheet(Weak<Sheet>),
}

impl PartialEq for Shows {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Shows::File(one), Shows::File(other)) => one == other,
            (Shows::Sheet(one), Shows::Sheet(other)) => one.ptr_eq(other),
            _ => false,
        }
    }
}

/// A picture as marked: what it shows, and the cells it takes.
#[derive(Debug, Clone, PartialEq)]
struct Marked {
    shows: Shows,
    columns: u16,
    rows: u16,
}

impl Marked {
    /// Whether it is a drawing nobody keeps any more: no line carries its mark.
    fn is_gone(&self) -> bool {
        matches!(&self.shows, Shows::Sheet(sheet) if sheet.strong_count() == 0)
    }

    /// The number kitty knows its image by: a drawing is one whatever cells it takes. None for a drawing that is gone.
    fn kittys(&self, number: u16) -> Option<u32> {
        match &self.shows {
            Shows::File(_) => Some(number.into()),
            Shows::Sheet(sheet) => Some(SHEETS + sheet.upgrade()?.number),
        }
    }
}

/// Where kitty's numbers for drawings begin: below, each picture of a file has its mark's.
const SHEETS: u32 = 0x1_0000;

/// The pictures marked so far, by their number (one more than their place): the same image at the same size keeps
/// its number from frame to frame.
static MARKED: Mutex<Vec<Marked>> = Mutex::new(Vec::new());

/// The number a picture's cells carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark(u16);

impl Mark {
    /// The `columns` × `rows` blank cells of the picture, marked.
    pub fn cells(self, columns: u16, rows: u16) -> Vec<Line<'static>> {
        let blank = " ".repeat(usize::from(columns));
        (0..rows)
            .map(|row| Line::from(Span::styled(blank.clone(), self.of_row(row))))
            .collect()
    }

    fn of_row(self, row: u16) -> Style {
        let colour = |number: u16| {
            let [high, low] = number.to_be_bytes();
            Color::Rgb(MARK_RED, high, low)
        };
        // A blank cell shows no ink.
        Style::default()
            .underline_color(colour(self.0))
            .fg(colour(row))
    }
}

/// The mark of `image` drawn in `columns` × `rows` cells; `None` once [`MOST`] pictures are marked.
pub fn mark(image: &glut::images::Image, columns: u16, rows: u16) -> Option<Mark> {
    mark_of(Shows::File(image.clone()), columns, rows)
}

/// The mark of the drawing `sheet` in `columns` × `rows` cells, as [`mark`].
pub fn mark_sheet(sheet: &Arc<Sheet>, columns: u16, rows: u16) -> Option<Mark> {
    mark_of(Shows::Sheet(Arc::downgrade(sheet)), columns, rows)
}

fn mark_of(shows: Shows, columns: u16, rows: u16) -> Option<Mark> {
    let wanted = Marked {
        shows,
        columns,
        rows,
    };
    let mut marked = MARKED.lock().unwrap_or_else(PoisonError::into_inner);
    let at = match marked.iter().position(|known| *known == wanted) {
        Some(at) => at,
        // The window made wider and narrower marks every drawing anew each time.
        None => match marked.iter().position(Marked::is_gone) {
            Some(gone) => {
                marked[gone] = wanted;
                gone
            }
            None if marked.len() < MOST => {
                marked.push(wanted);
                marked.len() - 1
            }
            None => return None,
        },
    };
    u16::try_from(at + 1).ok().map(Mark)
}

/// Where a picture stands, and which rows of it do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    /// Its first cell.
    x: u16,
    y: u16,
    /// The first row of the picture that shows, and how many.
    first: u16,
    shown: u16,
}

/// A picture standing on the screen, or the part of it that does.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its mark's number: the image at its size.
    number: u16,
    place: Place,
    picture: Marked,
}

/// The marked picture and row a cell stands for, its marks wiped.
fn wiped(cell: &mut ratatui::buffer::Cell) -> Option<(u16, u16)> {
    let (Color::Rgb(MARK_RED, high, low), Color::Rgb(MARK_RED, row_high, row_low)) =
        (cell.underline_color, cell.fg)
    else {
        return None;
    };
    cell.underline_color = Color::Reset;
    cell.fg = Color::Reset;
    Some((
        u16::from_be_bytes([high, low]),
        u16::from_be_bytes([row_high, row_low]),
    ))
}

/// The pictures of the frame drawn into `buffer` — the same picture as often as it stands, in two panes say, and each
/// part of it that nothing lies on; every mark wiped, so the frame goes out as it looks.
pub fn take(buffer: &mut Buffer) -> Vec<Placed> {
    let area = buffer.area;
    let mut marks: HashMap<(u16, u16), (u16, u16)> = HashMap::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(mark) = buffer.cell_mut((x, y)).and_then(wiped) {
                marks.insert((x, y), mark);
            }
        }
    }
    let known = MARKED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut placed: Vec<Placed> = Vec::new();
    let mut starts: Vec<(u16, u16)> = marks.keys().copied().collect();
    // Column by column, from the top: a row of a picture follows the one above it.
    starts.sort_unstable();
    for (x, y) in starts {
        let mark @ (number, row) = marks[&(x, y)];
        let picture = usize::from(number).checked_sub(1);
        let Some(picture) = picture.and_then(|at| known.get(at)) else {
            continue;
        };
        // A row that something lies on is none, however little of it.
        let is_start = x == 0 || marks.get(&(x - 1, y)) != Some(&mark);
        let is_whole =
            || (0..picture.columns).all(|column| marks.get(&(x + column, y)) == Some(&mark));
        if !is_start || !is_whole() {
            continue;
        }
        let above = placed.last_mut().filter(|above| {
            let Place {
                x: there,
                y: top,
                first,
                shown,
            } = above.place;
            above.number == number && there == x && top + shown == y && first + shown == row
        });
        match above {
            Some(above) => above.place.shown += 1,
            None => placed.push(Placed {
                number,
                place: Place {
                    x,
                    y,
                    first: row,
                    shown: 1,
                },
                picture: picture.clone(),
            }),
        }
    }
    placed.sort_by_key(|placed| (placed.number, placed.place.y, placed.place.x));
    placed
}

/// What the terminal holds of Glut's pictures: those whose data kitty keeps, the data iTerm2 is sent again, and
/// where each picture stands now.
#[derive(Debug, Default)]
pub struct Screen {
    /// By the number kitty knows an image by.
    sent: HashMap<u32, Sent>,
    data: HashMap<u16, String>,
    standing: HashMap<u16, Stands>,
    /// Counts the frames in which a picture moved.
    frame: u64,
}

/// A picture and every place it stands at.
#[derive(Debug, Clone, PartialEq)]
struct Stands {
    picture: Marked,
    places: Vec<Place>,
}

/// An image kitty keeps.
#[derive(Debug)]
struct Sent {
    /// In pixels.
    size: (u32, u32),
    /// The drawing it is; its data goes with it.
    sheet: Option<Weak<Sheet>>,
    /// The frame it was placed in last.
    placed: u64,
}

impl Sent {
    fn bytes(&self) -> usize {
        self.size.0 as usize * self.size.1 as usize * 4
    }
}

impl Screen {
    /// The screen was cleared, or left and taken again (an editor, the scrollback): every picture taken away and its
    /// data forgotten — sent again when it is next shown — whatever the terminal itself dropped.
    ///
    /// # Errors
    ///
    /// What writing to the terminal fails at.
    pub fn cleared(&mut self, out: &mut impl Write) -> io::Result<()> {
        if !self.sent.is_empty() {
            // `d=A`: every placement of Glut's and its data.
            queue!(out, style::Print("\x1b_Ga=d,d=A,q=2\x1b\\"))?;
            out.flush()?;
        }
        self.sent.clear();
        self.standing.clear();
        Ok(())
    }

    /// Whether any picture stands or was sent: what leaving the inline drawing has to take away.
    pub fn holds_any(&self) -> bool {
        !self.sent.is_empty() || !self.standing.is_empty()
    }

    /// The frame's `pictures` shown as `protocol` draws them: one gone or moved taken away, one new or moved placed.
    /// Returns whether the screen must be drawn anew from blank — iTerm2 draws a picture into its cells, which only
    /// text written over them takes away.
    ///
    /// # Errors
    ///
    /// What writing to the terminal fails at.
    pub fn show(
        &mut self,
        out: &mut impl Write,
        protocol: Protocol,
        pictures: &[Placed],
    ) -> io::Result<bool> {
        let mut now: HashMap<u16, Stands> = HashMap::new();
        for placed in pictures {
            let stands = now.entry(placed.number).or_insert_with(|| Stands {
                picture: placed.picture.clone(),
                places: Vec::new(),
            });
            stands.places.push(placed.place);
        }
        self.forget(out)?;
        let changed: Vec<u16> = self
            .standing
            .keys()
            .chain(now.keys())
            .copied()
            .collect::<HashSet<u16>>()
            .into_iter()
            .filter(|number| self.standing.get(number) != now.get(number))
            .collect();
        if changed.is_empty() {
            return Ok(false);
        }
        let gone = changed
            .iter()
            .any(|number| self.standing.contains_key(number));
        if protocol == Protocol::Iterm && gone {
            // Its cells keep the old picture: the screen is drawn anew, the pictures placed after.
            self.standing.clear();
            return Ok(true);
        }
        queue!(out, cursor::SavePosition)?;
        self.frame += 1;
        for (number, stands) in &now {
            let image = stands.picture.kittys(*number);
            if let Some(sent) = image.and_then(|image| self.sent.get_mut(&image)) {
                sent.placed = self.frame;
            }
        }
        for number in changed {
            if let Some(stood) = self.standing.remove(&number)
                && protocol == Protocol::Kitty
            {
                take_away(out, number, &stood)?;
            }
            let Some(stands) = now.remove(&number) else {
                continue;
            };
            let placed = match protocol {
                Protocol::Kitty => self.place_in_kitty(out, number, &stands)?,
                Protocol::Iterm => self.place_in_iterm(out, number, &stands)?,
            };
            // One whose data is not ready is placed once it is: the next frame finds it among the changed. One that
            // cannot be read is not read again every frame.
            if placed {
                self.standing.insert(number, stands);
            }
        }
        queue!(out, cursor::RestorePosition)?;
        out.flush()?;
        Ok(false)
    }

    /// The drawings nobody keeps any more go out of the terminal's memory.
    fn forget(&mut self, out: &mut impl Write) -> io::Result<()> {
        let is_gone = |sent: &Sent| {
            let sheet = sent.sheet.as_ref();
            sheet.is_some_and(|sheet| sheet.strong_count() == 0)
        };
        let gone: Vec<u32> = self
            .sent
            .iter()
            .filter(|(_, sent)| is_gone(sent))
            .map(|(image, _)| *image)
            .collect();
        for image in gone {
            self.drop_image(out, image)?;
        }
        Ok(())
    }

    /// Takes `image`, its placements and its data, out of kitty's memory (`d=I`).
    fn drop_image(&mut self, out: &mut impl Write, image: u32) -> io::Result<()> {
        self.sent.remove(&image);
        queue!(
            out,
            style::Print(format!("\x1b_Ga=d,d=I,i={image},q=2\x1b\\"))
        )
    }

    /// Sends kitty the PNG `png` as `image`; those placed longest ago go where all of them are too many.
    fn send(
        &mut self,
        out: &mut impl Write,
        image: u32,
        png: &str,
        (size, sheet): ((u32, u32), Option<Weak<Sheet>>),
    ) -> io::Result<()> {
        let sent = Sent {
            size,
            sheet,
            placed: self.frame,
        };
        let mut held = sent.bytes() + self.sent.values().map(Sent::bytes).sum::<usize>();
        let mut idle: Vec<(u64, u32, usize)> = self
            .sent
            .iter()
            .filter(|(_, sent)| sent.placed < self.frame)
            .map(|(image, sent)| (sent.placed, *image, sent.bytes()))
            .collect();
        idle.sort_unstable();
        for (_, old, bytes) in idle {
            if held <= MOST_SENT {
                break;
            }
            held -= bytes;
            self.drop_image(out, old)?;
        }
        send_kitty(out, image, png)?;
        self.sent.insert(image, sent);
        Ok(())
    }

    /// Places the picture `number` where it stands; `false` while its data is still made.
    fn place_in_kitty(
        &mut self,
        out: &mut impl Write,
        number: u16,
        stands: &Stands,
    ) -> io::Result<bool> {
        let picture = &stands.picture;
        let Some(image) = picture.kittys(number) else {
            return Ok(true);
        };
        if !self.sent.contains_key(&image) {
            match &picture.shows {
                Shows::File(file) => match data_of(number, picture, file) {
                    Data::Ready(data) => self.send(out, image, &data.png, (data.size, None))?,
                    Data::Unreadable => return Ok(true),
                    Data::Wait => return Ok(false),
                },
                Shows::Sheet(weak) => {
                    let Some(sheet) = weak.upgrade() else {
                        return Ok(true);
                    };
                    self.send(out, image, &sheet.png, (sheet.size, Some(weak.clone())))?;
                }
            }
        }
        let size = self.sent[&image].size;
        for (at, place) in stands.places.iter().enumerate() {
            let placement = placement(number, at);
            let part = part_of(place, picture.rows, size)
                .map(|(top, high)| format!("x=0,y={top},w={},h={high},", size.0))
                .unwrap_or_default();
            let (columns, shown) = (picture.columns, place.shown);
            queue!(
                out,
                cursor::MoveTo(place.x, place.y),
                // The cursor stays (`C=1`).
                style::Print(format!(
                    "\x1b_Ga=p,i={image},p={placement},{part}c={columns},r={shown},C=1,q=2\x1b\\"
                ))
            )?;
        }
        Ok(true)
    }

    /// Writes the picture `number` into its cells wherever it stands; `false` while its data is still made.
    fn place_in_iterm(
        &mut self,
        out: &mut impl Write,
        number: u16,
        stands: &Stands,
    ) -> io::Result<bool> {
        let picture = &stands.picture;
        let sheet;
        let data = match &picture.shows {
            Shows::File(file) => match self.data.entry(number) {
                Entry::Occupied(data) => data.into_mut(),
                Entry::Vacant(free) => match data_of(number, picture, file) {
                    Data::Ready(data) => free.insert(data.png),
                    Data::Unreadable => return Ok(true),
                    Data::Wait => return Ok(false),
                },
            },
            Shows::Sheet(weak) => {
                sheet = weak.upgrade();
                match &sheet {
                    Some(sheet) => &sheet.png,
                    None => return Ok(true),
                }
            }
        };
        for place in &stands.places {
            let part;
            let data = if place.shown == picture.rows {
                data
            } else {
                // It draws no part of an image itself.
                match cut_out(data, place, picture.rows) {
                    Some(cut) => part = cut,
                    None => continue,
                }
                &part
            };
            let (columns, rows) = (picture.columns, place.shown);
            queue!(
                out,
                cursor::MoveTo(place.x, place.y),
                style::Print(format!(
                    "\x1b]1337;File=inline=1;width={columns};height={rows};preserveAspectRatio=0:{data}\x07"
                ))
            )?;
        }
        Ok(true)
    }
}

/// Takes every placement of the picture `number` away; its data stays for the next time it is placed.
fn take_away(out: &mut impl Write, number: u16, stood: &Stands) -> io::Result<()> {
    // The data of a drawing that is gone went, and every placement of it.
    let Some(image) = stood.picture.kittys(number) else {
        return Ok(());
    };
    for at in 0..stood.places.len() {
        let placement = placement(number, at);
        queue!(
            out,
            style::Print(format!("\x1b_Ga=d,d=i,i={image},p={placement},q=2\x1b\\"))
        )?;
    }
    Ok(())
}

/// The part of the PNG `data`, in base64 both, that `place` shows of its `rows` rows.
fn cut_out(data: &str, place: &Place, rows: u16) -> Option<String> {
    let png = glut::images::from_base64(data)?;
    let size = glut::images::dimensions(&png)?;
    let (top, high) = part_of(place, rows, size)?;
    let part = glut::images::part_of_png(&png, top, high).ok()?;
    Some(glut::images::to_base64(&part))
}

/// kitty's number for the place `at` where the picture `number` stands: its own among all placements of an image, which
/// may stand in two sizes.
fn placement(number: u16, at: usize) -> u32 {
    (u32::from(number) << 8) + u32::try_from(at + 1).unwrap_or(u32::MAX).min(0xff)
}

/// How far down the part of an image of `size` pixels begins that `place` shows of its `rows` rows, and how high it is;
/// none for the whole.
fn part_of(place: &Place, rows: u16, size: (u32, u32)) -> Option<(u32, u32)> {
    let at = |row: u16| size.1 * u32::from(row) / u32::from(rows.max(1));
    let top = at(place.first).min(size.1.saturating_sub(1));
    let high = at(place.first + place.shown).saturating_sub(top).max(1);
    (place.shown != rows).then_some((top, high))
}

/// A picture's data for the terminal (T47): ready, none where its image cannot be read, or still made beside the
/// screen.
enum Data {
    Ready(Made),
    Unreadable,
    Wait,
}

/// A picture as a PNG in base64, and its size in pixels.
struct Made {
    png: String,
    size: (u32, u32),
}

/// A picture's data as made beside the screen: still making, or made (`None` where it cannot be read).
enum Making {
    Under,
    Made(Option<Made>),
}

/// The data of the pictures made beside the screen, by their number, until a frame takes it.
static MADE: Mutex<Vec<(u16, Making)>> = Mutex::new(Vec::new());
/// The most made data waiting for a frame: a picture scrolled away before its data came is made again when it is
/// next shown, its data not kept meanwhile.
const MOST_MADE: usize = 8;

/// The data of the picture `number`, which shows the kept image `file`, made beside the screen where it listens.
fn data_of(number: u16, picture: &Marked, file: &glut::images::Image) -> Data {
    {
        let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
        match made.iter().position(|(kept, _)| *kept == number) {
            Some(at) if matches!(made[at].1, Making::Under) => return Data::Wait,
            Some(at) => {
                let (_, Making::Made(data)) = made.remove(at) else {
                    return Data::Wait;
                };
                return data.map_or(Data::Unreadable, Data::Ready);
            }
            None => made.push((number, Making::Under)),
        }
    }
    let image = file.clone();
    let (cell, _) = measured();
    let width = u32::from(picture.columns) * u32::from(cell.width);
    let height = u32::from(picture.rows) * u32::from(cell.height);
    let make = move || {
        let data = glut::images::png_within(&image, width, height).ok();
        let data = data.and_then(|png| {
            Some(Made {
                size: glut::images::dimensions(&png)?,
                png: glut::images::to_base64(&png),
            })
        });
        let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
        made.retain(|(kept, _)| *kept != number);
        made.push((number, Making::Made(data)));
        if made
            .iter()
            .filter(|(_, making)| matches!(making, Making::Made(_)))
            .count()
            > MOST_MADE
            && let Some(at) = made
                .iter()
                .position(|(_, making)| matches!(making, Making::Made(_)))
        {
            made.remove(at);
        }
    };
    match crate::pictures::beside(make) {
        Ok(()) => Data::Wait,
        Err(make) => {
            make();
            data_of(number, picture, file)
        }
    }
}

/// An image's data sent to kitty as image `number`, in chunks: kept, not yet placed (`a=t`).
fn send_kitty(out: &mut impl Write, number: u32, data: &str) -> io::Result<()> {
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(CHUNK).collect();
    for (at, chunk) in chunks.iter().enumerate() {
        let more = u8::from(at + 1 < chunks.len());
        let chunk = String::from_utf8_lossy(chunk);
        if at == 0 {
            queue!(
                out,
                style::Print(format!(
                    "\x1b_Ga=t,f=100,i={number},q=2,m={more};{chunk}\x1b\\"
                ))
            )?;
        } else {
            queue!(out, style::Print(format!("\x1b_Gm={more};{chunk}\x1b\\")))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    fn image() -> glut::images::Image {
        glut::images::Image {
            number: 1,
            path: std::path::PathBuf::from("/h/.glut/images/x.png"),
            media: "image/png".into(),
            width: 4,
            height: 2,
            bytes: 1,
        }
    }

    fn sheet(number: u32) -> Arc<Sheet> {
        Arc::new(Sheet {
            number,
            columns: 4,
            rows: 4,
            size: (40, 80),
            png: "QUJD".into(),
        })
    }

    /// Writes the picture `mark` of `columns` × `rows` cells into `buffer` at `x`, `y`.
    fn stand(buffer: &mut Buffer, mark: Mark, (columns, rows): (u16, u16), (x, y): (u16, u16)) {
        for (at, line) in mark.cells(columns, rows).iter().enumerate() {
            buffer.set_line(x, y + at as u16, line, columns);
        }
    }

    fn places(placed: &[Placed]) -> Vec<(u16, u16, u16, u16)> {
        let place = |placed: &Placed| {
            let Place { x, y, first, shown } = placed.place;
            (x, y, first, shown)
        };
        placed.iter().map(place).collect()
    }

    /// What `screen` tells kitty to show the pictures of `buffer`.
    fn shown(screen: &mut Screen, buffer: &mut Buffer) -> String {
        let mut out = Vec::new();
        let placed = take(buffer);
        assert!(!screen.show(&mut out, Protocol::Kitty, &placed).unwrap());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_picture_is_placed_as_often_as_it_stands_with_the_rows_that_do() {
        let mark_of_image = mark(&image(), 3, 2).unwrap();
        assert_ne!(
            mark(&image(), 5, 2),
            Some(mark_of_image),
            "another size, another picture"
        );
        assert_eq!(
            mark(&image(), 3, 2),
            Some(mark_of_image),
            "the same keeps its mark"
        );
        let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 8));
        // Twice side by side (two panes).
        stand(&mut buffer, mark_of_image, (3, 2), (0, 1));
        stand(&mut buffer, mark_of_image, (3, 2), (7, 1));
        assert_eq!(places(&take(&mut buffer)), [(0, 1, 0, 2), (7, 1, 0, 2)]);
        let blank = Buffer::empty(buffer.area);
        assert_eq!(buffer, blank, "the frame goes out unmarked");
        // Something lies on a corner of its third row: the rows above and below it stand.
        let high = mark(&image(), 4, 6).unwrap();
        stand(&mut buffer, high, (4, 6), (2, 0));
        buffer[(5, 2)].reset();
        assert_eq!(places(&take(&mut buffer)), [(2, 0, 0, 2), (2, 3, 3, 3)]);
        // Scrolled half away, its last rows stand at the top.
        for (at, line) in high.cells(4, 6)[4..].iter().enumerate() {
            buffer.set_line(2, at as u16, line, 4);
        }
        assert_eq!(places(&take(&mut buffer)), [(2, 0, 4, 2)]);
    }

    #[test]
    fn kitty_is_sent_a_drawing_once_and_shown_the_part_that_stands() {
        let drawing = sheet(9_001);
        let mut screen = Screen::default();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 8));
        let whole = mark_sheet(&drawing, 4, 4).unwrap();
        stand(&mut buffer, whole, (4, 4), (1, 1));
        let image = SHEETS + 9_001;
        let told = shown(&mut screen, &mut buffer);
        assert!(told.contains(&format!("a=t,f=100,i={image},q=2,m=0;QUJD")));
        let first = placement(whole.0, 0);
        assert!(
            told.contains(&format!(
                "\x1b[2;2H\x1b_Ga=p,i={image},p={first},c=4,r=4,C=1"
            )),
            "{told:?}"
        );
        assert_eq!(
            shown(&mut screen, &mut Buffer::empty(buffer.area))
                .matches("d=i")
                .count(),
            1
        );
        // Its two last rows at the top, and smaller beside it: the data is there.
        for (at, line) in whole.cells(4, 4)[2..].iter().enumerate() {
            buffer.set_line(0, at as u16, line, 4);
        }
        let small = mark_sheet(&drawing, 2, 2).unwrap();
        stand(&mut buffer, small, (2, 2), (6, 0));
        let told = shown(&mut screen, &mut buffer);
        assert!(!told.contains("a=t"), "{told:?}");
        assert!(told.contains(&format!("p={first},x=0,y=40,w=40,h=40,c=4,r=2")));
        let other = placement(small.0, 0);
        assert!(told.contains(&format!("p={other},c=2,r=2")));
        // Nobody keeps it any more: the terminal need not either.
        drop(drawing);
        let told = shown(&mut screen, &mut Buffer::empty(buffer.area));
        assert!(told.contains(&format!("a=d,d=I,i={image}")), "{told:?}");
        assert!(!screen.holds_any());
    }

    /// The PNG in what iTerm2 was told, and its cells.
    fn inline(told: &str) -> (String, (u32, u32)) {
        let (cells, data) = told
            .split_once("inline=1;")
            .unwrap()
            .1
            .split_once(':')
            .unwrap();
        let png = glut::images::from_base64(data.split_once('\x07').unwrap().0).unwrap();
        (cells.to_owned(), glut::images::dimensions(&png).unwrap())
    }

    #[test]
    fn iterm_is_sent_the_part_of_a_drawing_that_stands() {
        let png = glut::images::png(40, 80, vec![0; 40 * 80 * 4]).unwrap();
        let drawing = Arc::new(Sheet {
            png: glut::images::to_base64(&png),
            ..Arc::into_inner(sheet(9_002)).unwrap()
        });
        let mark = mark_sheet(&drawing, 4, 4).unwrap();
        let mut screen = Screen::default();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 8));
        let mut show = |buffer: &mut Buffer| {
            let mut out = Vec::new();
            let placed = take(buffer);
            let anew = screen.show(&mut out, Protocol::Iterm, &placed).unwrap();
            (anew, String::from_utf8(out).unwrap())
        };
        stand(&mut buffer, mark, (4, 4), (0, 0));
        let (anew, told) = show(&mut buffer);
        assert!(!anew);
        let whole = "width=4;height=4;preserveAspectRatio=0".to_owned();
        assert_eq!(inline(&told), (whole, (40, 80)));
        for (at, line) in mark.cells(4, 4)[1..].iter().enumerate() {
            buffer.set_line(0, at as u16, line, 4);
        }
        // The one that stood is still in its cells: from blank, then what is left of it.
        let left = buffer.clone();
        assert!(show(&mut buffer).0);
        let (anew, told) = show(&mut left.clone());
        assert!(!anew);
        let part = "width=4;height=3;preserveAspectRatio=0".to_owned();
        assert_eq!(inline(&told), (part, (40, 60)));
    }

    #[test]
    fn kitty_keeps_no_more_than_it_has_room_for() {
        let mut screen = Screen::default();
        let mut out = Vec::new();
        let large = (5_000, 5_000);
        for image in 1..=3 {
            screen.frame += 1;
            screen.send(&mut out, image, "QUJD", (large, None)).unwrap();
        }
        // A hundred megabytes each: the one placed longest ago went.
        let mut kept: Vec<u32> = screen.sent.keys().copied().collect();
        kept.sort_unstable();
        assert_eq!(kept, [2, 3]);
        let told = String::from_utf8(out).unwrap();
        assert!(told.contains("a=d,d=I,i=1,") && !told.contains("a=d,d=I,i=2,"));
        // Those that stand in this very frame all stay.
        screen
            .send(&mut Vec::new(), 4, "QUJD", (large, None))
            .unwrap();
        assert!(screen.sent.contains_key(&3) && screen.sent.contains_key(&4));
    }

    #[test]
    fn the_number_of_a_drawing_that_is_gone_is_given_again() {
        let first = sheet(9_003);
        let mark = mark_sheet(&first, 4, 4).unwrap();
        let mut screen = Screen::default();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 8));
        stand(&mut buffer, mark, (4, 4), (0, 0));
        shown(&mut screen, &mut buffer);
        drop(first);
        let second = sheet(9_004);
        // Whichever number it gets, it is told from the one that stood there.
        MARKED.lock().unwrap()[usize::from(mark.0) - 1].shows =
            Shows::Sheet(Arc::downgrade(&second));
        stand(&mut buffer, mark, (4, 4), (0, 0));
        let told = shown(&mut screen, &mut buffer);
        assert!(
            told.contains(&format!("a=p,i={}", SHEETS + 9_004)),
            "{told:?}"
        );
    }

    #[test]
    fn kitty_sends_an_image_once_in_chunks_and_takes_away_what_went() {
        let mut out = Vec::new();
        send_kitty(&mut out, 7, &"A".repeat(CHUNK + 10)).unwrap();
        let sent = String::from_utf8(out).unwrap();
        assert!(sent.starts_with("\x1b_Ga=t,f=100,i=7,q=2,m=1;"));
        assert!(sent.contains("\x1b_Gm=0;AAAAAAAAAA\x1b\\"));
        // A picture gone is taken away; on iTerm2 the screen is drawn anew instead.
        let number = mark(&image(), 9, 9).unwrap().0;
        let stood = || Stands {
            picture: Marked {
                shows: Shows::File(image()),
                columns: 9,
                rows: 9,
            },
            places: vec![Place {
                x: 1,
                y: 1,
                first: 0,
                shown: 9,
            }],
        };
        let mut screen = Screen::default();
        screen.standing.insert(number, stood());
        let told = shown(&mut screen, &mut Buffer::empty(Rect::new(0, 0, 4, 4)));
        let gone = placement(number, 0);
        assert!(told.contains(&format!("\x1b_Ga=d,d=i,i={number},p={gone},q=2\x1b\\")));
        screen.standing.insert(number, stood());
        assert!(screen.show(&mut Vec::new(), Protocol::Iterm, &[]).unwrap());
        // Cleared, it forgets what it sent, and says so to the terminal.
        let sent = Sent {
            size: (1, 1),
            sheet: None,
            placed: 0,
        };
        screen.sent.insert(number.into(), sent);
        let mut out = Vec::new();
        screen.cleared(&mut out).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("d=A"));
        assert!(!screen.holds_any());
    }
}
