#![windows_subsystem = "windows"]
mod cfb;
mod doc;
mod docx;
mod grid;
mod office_art;
mod package;
mod ppt;
mod pptx;
mod render;
#[cfg(test)]
mod slide_tests;
mod slides;
mod word;
#[cfg(test)]
mod word_tests;
mod xls;
mod xlsx;

use grid::Grid;
use render::Renderer;
use std::{
    cell::RefCell,
    ffi::OsString,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::mpsc,
};
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT},
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::CF_UNICODETEXT},
    UI::{
        Controls::{Dialogs::*, SetScrollInfo},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
        WindowsAndMessaging::*,
    },
};
use windows::core::{PCWSTR, PWSTR, w};
use word::Word;
const MIB: u64 = 1 << 20;
const LARGE: &str = "データが大きすぎるため開けません";

#[derive(Default)]
struct Axis {
    extent: f64,
    edges: Vec<f64>,
    offset: f64,
    page: f64,
}
impl Axis {
    fn init(&mut self, count: usize, mut size: impl FnMut(usize) -> f64) {
        self.extent = 0.;
        self.edges.clear();
        self.edges.push(0.);
        let mut sum = 0.;
        for i in 0..count {
            let v = size(i);
            if v > 0. {
                sum += v.max(6.)
            }
            self.edges.push(sum);
        }
    }
    fn total(&self) -> f64 {
        self.edges
            .last()
            .copied()
            .unwrap_or_default()
            .max(self.extent)
    }
    fn coordinate(&self, value: f64) -> f64 {
        let i = value as usize;
        self.edges[i] + (self.edges[i + 1] - self.edges[i]) * value.fract()
    }
    fn hit(&self, x: f64) -> Option<usize> {
        let p = (x + self.offset).clamp(0., (self.total() - 0.001).max(0.));
        self.edges
            .partition_point(|v| *v <= p)
            .checked_sub(1)
            .filter(|i| i + 1 < self.edges.len())
    }
    fn visible(&self) -> Vec<usize> {
        let mut v = Vec::new();
        let mut i = self
            .edges
            .partition_point(|&edge| edge <= self.offset)
            .max(1);
        while i < self.edges.len() && self.edges[i - 1] < self.offset + self.page {
            v.push(i - 1);
            let end = self.edges[i];
            i += self.edges[i..].partition_point(|&edge| edge <= end);
        }
        v
    }
    fn reveal(&mut self, i: usize) {
        self.offset = self
            .offset
            .max(self.edges[i + 1] - self.page)
            .min(self.edges[i]);
    }
    fn bar(&mut self, h: HWND, bar: SCROLLBAR_CONSTANTS) {
        self.offset = self.offset.clamp(0., (self.total() - self.page).max(0.));
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS | SIF_DISABLENOSCROLL,
            nMax: (self.total().ceil() as i32 - 1).max(0),
            nPage: self.page.ceil() as u32,
            nPos: self.offset.round() as i32,
            ..Default::default()
        };
        unsafe {
            SetScrollInfo(h, bar, &info, true);
        }
    }
    fn scroll(&mut self, h: HWND, bar: SCROLLBAR_CONSTANTS, cmd: u16) {
        self.offset = match SCROLLBAR_COMMAND(cmd as i32) {
            SB_LINEUP => self.offset - 36.,
            SB_LINEDOWN => self.offset + 36.,
            SB_PAGEUP => self.offset - self.page,
            SB_PAGEDOWN => self.offset + self.page,
            SB_TOP => 0.,
            SB_BOTTOM => self.total(),
            SB_THUMBPOSITION | SB_THUMBTRACK => {
                let mut info = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_TRACKPOS,
                    ..Default::default()
                };
                if unsafe { GetScrollInfo(h, bar, &mut info) }.is_ok() {
                    info.nTrackPos as f64
                } else {
                    self.offset
                }
            }
            _ => self.offset,
        };
    }
}

#[derive(Default)]
struct View {
    x: Axis,
    y: Axis,
    zoom: f64,
    width: f64,
    height: f64,
    drag: bool,
    message: String,
}
impl View {
    fn zoom(&mut self, delta: f64) {
        let old = self.zoom;
        self.zoom = (old + delta).clamp(0.5, 3.);
        self.x.offset *= self.zoom / old;
        self.y.offset *= self.zoom / old;
    }
}
enum Document {
    Excel(Grid),
    Word(Word),
    Slides(slides::Deck),
}
impl Document {
    fn find(&mut self, v: &mut View, q: &str, back: bool) {
        match self {
            Self::Excel(g) => g.find(v, q, back),
            Self::Word(w) => w.find(v, q, back),
            Self::Slides(s) => s.find(v, q, back),
        }
    }
    fn key(&mut self, v: &mut View, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        match self {
            Self::Excel(g) => g.key(v, k, ctrl, shift),
            Self::Word(w) => w.key(v, k, ctrl),
            Self::Slides(s) => s.key(v, k, ctrl),
        }
    }
    fn mouse(&mut self, v: &mut View, x: f64, y: f64, down: bool) {
        match self {
            Self::Excel(g) => g.mouse(v, x, y, down),
            Self::Word(w) => w.mouse(v, x, y, down),
            Self::Slides(s) => s.mouse(v, x, y, down),
        }
    }
    fn copy(&self) -> Result<Vec<u16>, String> {
        match self {
            Self::Excel(g) => g.tsv(),
            Self::Word(w) => w.copy(),
            Self::Slides(s) => s.copy(),
        }
    }
    fn resize(&self, v: &mut View) {
        match self {
            Self::Excel(g) => g.resize(v),
            Self::Word(w) => w.resize(v),
            Self::Slides(s) => s.resize(v),
        }
    }
    fn rescale(&mut self, v: &mut View) {
        match self {
            Self::Excel(g) => g.rescale(v),
            Self::Word(w) => w.rescale(v),
            Self::Slides(s) => s.rescale(v),
        }
    }
    fn start(&mut self, v: &mut View) {
        v.drag = false;
        v.x = Axis::default();
        v.y = Axis::default();
        v.message.clear();
        match self {
            Self::Excel(g) => g.start(v),
            Self::Word(w) => w.rescale(v),
            Self::Slides(s) => s.rescale(v),
        }
        self.resize(v)
    }
}
type Loaded = Result<Document, String>;
fn load(path: &Path) -> Loaded {
    if path
        .as_os_str()
        .to_string_lossy()
        .replace('/', "\\")
        .starts_with("\\\\")
    {
        return Err(
            "ネットワークまたは特殊なパスは開けません。ローカルのファイルを指定してください".into(),
        );
    }
    let file = std::fs::File::open(path).map_err(|_| "ファイルを開けませんでした")?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 512 * MIB)
    {
        return Err(LARGE.into());
    }
    let mut doc = package::parse(std::io::BufReader::new(file))?;
    match &mut doc {
        Document::Word(w) => w.prepare()?,
        Document::Slides(s) => s.prepare()?,
        _ => {}
    }
    Ok(doc)
}

struct App {
    view: View,
    document: Document,
    renderer: Renderer,
    path: Option<PathBuf>,
    rx: Option<mpsc::Receiver<Loaded>>,
    pending: bool,
    find: Box<FINDREPLACEW>,
    buffer: Vec<u16>,
    dialog: Option<HWND>,
    query: String,
}
impl App {
    fn open(&mut self, h: HWND, path: PathBuf) {
        if let Document::Slides(d) = &mut self.document {
            d.playback = None;
        }
        self.path = Some(path.clone());
        self.view.message = "読み込み中…".into();
        if self.rx.is_some() {
            self.pending = true;
            return;
        }
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .spawn(move || {
                let _ = tx.send(load(&path));
            })
            .is_err()
        {
            self.view.message = "読み込みを開始できませんでした".into();
            return;
        }
        self.rx = Some(rx);
        unsafe {
            SetTimer(Some(h), 1, 40, None);
        }
    }
    fn poll(&mut self, h: HWND) {
        let Some(rx) = &self.rx else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("読み込みに失敗しました".into()),
        };
        self.rx = None;
        unsafe {
            let _ = KillTimer(Some(h), 1);
        }
        if let Some(path) = &self.path
            && std::mem::take(&mut self.pending)
        {
            self.open(h, path.clone());
            return;
        }
        self.renderer.clear_images();
        let v = &mut self.view;
        match result {
            Ok(mut doc) => {
                doc.start(v);
                self.document = doc;
            }
            Err(e) => {
                self.document = Document::Excel(Grid::default());
                self.document.start(v);
                v.message = e;
            }
        }
        let title = format!(
            "{}  —  QuietOffice",
            self.path
                .as_ref()
                .and_then(|p| p.file_name())
                .unwrap_or_default()
                .to_string_lossy()
        );
        unsafe {
            let _ = SetWindowTextW(h, PCWSTR(wide_null(&title).as_ptr()));
        }
    }
    fn refresh(&mut self, h: HWND) {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(h, &mut rect);
        }
        let scale = unsafe { GetDpiForWindow(h) }.max(1) as f64 / 96.;
        let v = &mut self.view;
        v.width = rect.right as f64 / scale;
        v.height = rect.bottom as f64 / scale;
        self.document.resize(v);
        v.x.bar(h, SB_HORZ);
        v.y.bar(h, SB_VERT);
        if let Document::Slides(d) = &mut self.document
            && d.playback.as_ref().is_some_and(|p| p.page != d.current(v))
        {
            d.playback = None;
        }
        if self.rx.is_some() {
            v.message = "読み込み中…".into()
        }
        unsafe {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
    fn search(&mut self, h: HWND) {
        if let Some(d) = self.dialog {
            unsafe {
                let _ = SetForegroundWindow(d);
            }
            return;
        }
        *self.find = FINDREPLACEW {
            lStructSize: size_of::<FINDREPLACEW>() as u32,
            hwndOwner: h,
            Flags: FR_DOWN | FR_HIDEWHOLEWORD | FR_HIDEMATCHCASE,
            lpstrFindWhat: PWSTR(self.buffer.as_mut_ptr()),
            wFindWhatLen: self.buffer.len() as u16,
            ..Default::default()
        };
        let d = unsafe { FindTextW(&mut *self.find) };
        if !d.is_invalid() {
            self.dialog = Some(d)
        } else {
            self.view.message = "検索画面を開けません".into()
        }
    }
    fn key(&mut self, h: HWND, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let v = &mut self.view;
        match k {
            VK_SPACE if !ctrl && self.rx.is_none() => {
                if let Document::Slides(d) = &mut self.document
                    && d.play(v)
                    && unsafe { SetTimer(Some(h), 3, 33, None) } == 0
                {
                    d.playback = None;
                    v.message = "再生を開始できませんでした".into();
                }
            }
            VK_F if ctrl => self.search(h),
            VK_F3 if self.query.is_empty() => self.search(h),
            VK_F3 => self.document.find(v, &self.query, shift),
            VK_F5 => {
                if let Some(p) = self.path.clone() {
                    self.open(h, p)
                }
            }
            VK_C if ctrl
                && self.rx.is_none()
                && !matches!(&self.document, Document::Excel(g) if g.sheets.is_empty()) =>
            {
                if let Err(e) = self
                    .document
                    .copy()
                    .and_then(|text| copy_utf16_to_clipboard(h, &text))
                {
                    v.message = e
                }
            }
            VK_LEFT if !shift => v.x.offset -= 48.,
            VK_RIGHT if !shift => v.x.offset += 48.,
            VK_UP => v.y.offset -= 32.,
            VK_DOWN => v.y.offset += 32.,
            VK_PRIOR if !ctrl => v.y.offset -= v.y.page,
            VK_NEXT if !ctrl => v.y.offset += v.y.page,
            VK_HOME => {
                v.x.offset = 0.;
                if ctrl {
                    v.y.offset = 0.;
                    self.document.key(v, k, ctrl, shift);
                }
            }
            VK_END => {
                v.x.offset = v.x.total();
                if ctrl {
                    v.y.offset = v.y.total()
                }
            }
            _ => self.document.key(v, k, ctrl, shift),
        }
    }
}

thread_local! {
 static APP:RefCell<Option<App>>=const {RefCell::new(None)};
 static FIND:u32=unsafe{RegisterWindowMessageW(FINDMSGSTRINGW)};
}
fn pressed(v: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(v.0 as i32) < 0 }
}
unsafe extern "system" fn window_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(
                    h,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(Some(h), None, false);
                return LRESULT(0);
            }
            _ => {}
        }
        let ctrl = pressed(VK_CONTROL);
        let key = VIRTUAL_KEY(w.0 as u16);
        let path = if msg == WM_KEYDOWN && ctrl && key == VK_O {
            choose_file(h)
        } else if msg == WM_DROPFILES {
            let drop = HDROP(w.0 as _);
            let p = first_dropped_file(drop);
            DragFinish(drop);
            p
        } else {
            None
        };
        let handled = APP.with(|state| {
            let Ok(mut app) = state.try_borrow_mut() else {
                return false;
            };
            let Some(app) = app.as_mut() else {
                return false;
            };
            if let Some(p) = path {
                app.open(h, p)
            } else if FIND.with(|id| *id == msg && msg != 0) {
                let flags = app.find.Flags;
                if flags.contains(FR_DIALOGTERM) {
                    app.dialog = None
                } else if flags.contains(FR_FINDNEXT) {
                    let end = app
                        .buffer
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(app.buffer.len());
                    app.query = String::from_utf16_lossy(&app.buffer[..end]);
                    app.document
                        .find(&mut app.view, &app.query, !flags.contains(FR_DOWN));
                }
            } else {
                let v = &mut app.view;
                match msg {
                    #[cfg(test)]
                    WM_APP => {
                        // Noninteractive desktops do not expose window pixels.
                        // tools/gui.ps1 requests a frame from the live test viewer.
                        let dpi = GetDpiForWindow(h).max(1);
                        if app.renderer.paint(h, dpi, v, &mut app.document).is_ok() {
                            app.renderer.save_test_frame();
                        }
                        return true;
                    }
                    WM_PAINT => {
                        let mut ps = PAINTSTRUCT::default();
                        let _ = BeginPaint(h, &mut ps);
                        let dpi = GetDpiForWindow(h).max(1);
                        if app.renderer.paint(h, dpi, v, &mut app.document).is_err() {
                            app.renderer.reset();
                            let _ = app.renderer.paint(h, dpi, v, &mut app.document);
                        }
                        let _ = EndPaint(h, &ps);
                        return true;
                    }
                    WM_TIMER if w.0 == 3 => {
                        let playing = if let Document::Slides(d) = &mut app.document {
                            d.tick()
                        } else {
                            false
                        };
                        if !playing {
                            let _ = KillTimer(Some(h), 3);
                        }
                        let _ = InvalidateRect(Some(h), None, false);
                        return true;
                    }
                    WM_TIMER if w.0 == 1 => {
                        app.poll(h);
                        if app.rx.is_some() {
                            return true;
                        }
                    }
                    WM_SIZE => {}
                    WM_KEYDOWN if key == VK_SPACE && l.0 & (1 << 30) != 0 => return true,
                    WM_KEYDOWN => app.key(h, key, ctrl, pressed(VK_SHIFT)),
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                        let delta = (w.0 >> 16) as i16 as f64 / 120.;
                        if ctrl {
                            v.zoom(delta * 0.1);
                            app.document.rescale(v);
                        } else if msg == WM_MOUSEHWHEEL {
                            v.x.offset += delta * 80.
                        } else if pressed(VK_SHIFT) {
                            v.x.offset -= delta * 80.
                        } else {
                            v.y.offset -= delta * 72.
                        }
                    }
                    WM_HSCROLL => v.x.scroll(h, SB_HORZ, w.0 as u16),
                    WM_VSCROLL => v.y.scroll(h, SB_VERT, w.0 as u16),
                    WM_CAPTURECHANGED => v.drag = false,
                    WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                        let down = msg == WM_LBUTTONDOWN;
                        if !down && !v.drag {
                            return true;
                        }
                        let scale = 96. / GetDpiForWindow(h).max(1) as f64;
                        app.document.mouse(
                            v,
                            l.0 as i16 as f64 * scale,
                            (l.0 >> 16) as i16 as f64 * scale,
                            down,
                        );
                        if down && v.drag {
                            let _ = SetCapture(h);
                        }
                        if msg == WM_LBUTTONUP {
                            v.drag = false;
                            let _ = ReleaseCapture();
                        }
                    }
                    _ => return false,
                }
            }
            app.refresh(h);
            true
        });
        if handled {
            LRESULT(0)
        } else {
            DefWindowProcW(h, msg, w, l)
        }
    }
}

fn main() {
    if run().is_err() {
        unsafe {
            MessageBoxW(
                None,
                w!("ウィンドウを初期化できませんでした"),
                w!("QuietOffice"),
                MB_ICONERROR,
            );
        }
    }
}
fn run() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(
            Some(instance),
            windows::core::PCWSTR(std::ptr::without_provenance(1)),
        )?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("QuietOffice"),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_win32());
        }
        let h = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("QuietOffice"),
            WS_OVERLAPPEDWINDOW | WS_HSCROLL | WS_VSCROLL,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance),
            None,
        )?;
        let mut app = App {
            document: Document::Excel(Grid::default()),
            view: View {
                zoom: 1.,
                message:
                    "Word・Excel・PowerPoint ファイルをドロップするか、Ctrl+O で開いてください"
                        .into(),
                ..Default::default()
            },
            renderer: Renderer::new()?,
            path: None,
            rx: None,
            pending: false,
            find: Box::default(),
            buffer: vec![0; 1024],
            dialog: None,
            query: String::new(),
        };
        if let Some(path) = std::env::args_os().nth(1) {
            app.open(h, path.into())
        }
        app.refresh(h);
        APP.set(Some(app));
        DragAcceptFiles(h, true);
        let _ = ShowWindow(h, SW_SHOWDEFAULT);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if let Some(d) = APP.with_borrow(|a| a.as_ref().and_then(|a| a.dialog))
                && IsDialogMessageW(d, &msg).as_bool()
            {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn choose_file(hwnd: HWND) -> Option<PathBuf> {
    let filter = wide_null(
        "Word・Excel・PowerPoint\0*.doc;*.docx;*.xls;*.xlsx;*.ppt;*.pptx\0Word (*.doc, *.docx)\0*.doc;*.docx\0Excel (*.xls, *.xlsx)\0*.xls;*.xlsx\0PowerPoint (*.ppt, *.pptx)\0*.ppt;*.pptx\0すべてのファイル (*.*)\0*.*\0",
    );
    let mut path_buffer = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path_buffer.as_mut_ptr()),
        nMaxFile: path_buffer.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        return None;
    }
    let length = path_buffer.iter().position(|value| *value == 0)?;
    Some(PathBuf::from(OsString::from_wide(&path_buffer[..length])))
}

fn copy_utf16_to_clipboard(hwnd: HWND, text: &[u16]) -> Result<(), String> {
    let mut payload = Vec::with_capacity(text.len() + 1);
    payload.extend_from_slice(text);
    payload.push(0);

    unsafe {
        OpenClipboard(Some(hwnd))
            .map_err(|error| format!("クリップボードへのコピーに失敗しました。\n\n{error}"))?;
        let result = (|| -> Result<(), String> {
            EmptyClipboard()
                .map_err(|error| format!("クリップボードへのコピーに失敗しました。\n\n{error}"))?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, payload.len() * size_of::<u16>())
                .map_err(|error| format!("クリップボードへのコピーに失敗しました。\n\n{error}"))?;
            let destination = GlobalLock(memory).cast::<u16>();
            if destination.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err(format!(
                    "クリップボードへのコピーに失敗しました。\n\n{}",
                    windows::core::Error::from_win32()
                ));
            }
            std::ptr::copy_nonoverlapping(payload.as_ptr(), destination, payload.len());
            let _ = GlobalUnlock(memory);
            if let Err(error) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(format!(
                    "クリップボードへのコピーに失敗しました。\n\n{error}"
                ));
            }
            Ok(())
        })();
        let close_result = CloseClipboard()
            .map_err(|error| format!("クリップボードへのコピーに失敗しました。\n\n{error}"));
        result.and(close_result)
    }
}

fn first_dropped_file(drop: HDROP) -> Option<PathBuf> {
    let length = unsafe { DragQueryFileW(drop, 0, None) };
    if length == 0 {
        return None;
    }
    let mut buffer = vec![0u16; length as usize + 1];
    unsafe {
        DragQueryFileW(drop, 0, Some(&mut buffer));
    }
    Some(PathBuf::from(OsString::from_wide(
        &buffer[..length as usize],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reuse synthetic unit-test inputs for the optional GUI tests.
    pub(crate) fn fixture(name: &str, data: Vec<u8>) -> Vec<u8> {
        if std::env::var("QUIETOFFICE_GUI_FIXTURES").as_deref() == Ok("1") {
            let dir = Path::new("target/gui/fixtures");
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(name), &data).unwrap();
        }
        data
    }

    #[test]
    #[ignore = "interactive loop driven by tools/gui.ps1"]
    fn gui_session() {
        assert_eq!(
            std::env::var("QUIETOFFICE_GUI_FIXTURES").as_deref(),
            Ok("1")
        );
        use windows::Win32::System::Com::*;
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let result = run();
        APP.set(None);
        unsafe { CoUninitialize() };
        result.unwrap();
    }

    #[test]
    fn visible_rows_skip_hidden_and_seek_to_end() {
        let mut a = Axis {
            page: 60.,
            ..Default::default()
        };
        a.init(100000, |r| if r == 1 || r == 2 { 0. } else { 20. });
        assert_eq!(a.visible(), [0, 3, 4]);
        assert_eq!(a.hit(20.), Some(3));
        a.reveal(99999);
        assert_eq!(a.visible(), [99997, 99998, 99999]);
        a.init(100000, |_| 0.);
        assert!(a.visible().is_empty());
        assert_eq!(a.hit(0.), None);
    }
}
