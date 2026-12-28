//! Finds controls and acts on them. The same code serves the user's windows and the separate session.
use crate::{
    pointer::{self, Press},
    vision,
};
use offhand_core::*;
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::*, Variant::VARIANT},
        UI::{Accessibility::*, Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
    },
};
pub type Answer = std::result::Result<Value, String>;
type Element = IUIAutomationElement;
/// An undo step keeps the previous text in the panel's memory, so it has to stay reasonable.
const UNDO_LIMIT: usize = 20_000;
const LIST_LIMIT: usize = 250;

fn kind(n: i32) -> &'static str {
    const NAMES: [&str; 41] = [
        "button",
        "calendar",
        "checkbox",
        "combo",
        "edit",
        "link",
        "image",
        "listItem",
        "list",
        "menu",
        "menuBar",
        "menuItem",
        "progress",
        "radio",
        "scrollbar",
        "slider",
        "spinner",
        "status",
        "tab",
        "tabItem",
        "text",
        "toolbar",
        "tooltip",
        "tree",
        "treeItem",
        "custom",
        "group",
        "thumb",
        "grid",
        "dataItem",
        "document",
        "splitButton",
        "window",
        "pane",
        "header",
        "headerItem",
        "table",
        "title",
        "separator",
        "zoom",
        "appBar",
    ];
    NAMES.get((n - 50000) as usize).copied().unwrap_or("other")
}
struct Spot {
    el: Option<Element>,
    id: String,
    label: String,
    at: POINT,
}
pub struct Engine {
    pub h: HWND,
    pub real: bool,
    pub token: String,
    found: Option<(Spot, Option<Spot>)>,
}
unsafe fn uia() -> Result<IUIAutomation2> {
    let u: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    u.SetConnectionTimeout(1500)?;
    u.SetTransactionTimeout(2500)?;
    Ok(u)
}
unsafe fn controls(u: &IUIAutomation2, h: HWND) -> Result<IUIAutomationElementArray> {
    let cache = u.CreateCacheRequest()?;
    for prop in [
        UIA_ControlTypePropertyId,
        UIA_NamePropertyId,
        UIA_AutomationIdPropertyId,
        UIA_BoundingRectanglePropertyId,
        UIA_IsOffscreenPropertyId,
        UIA_IsPasswordPropertyId,
        UIA_IsEnabledPropertyId,
        UIA_NativeWindowHandlePropertyId,
    ] {
        cache.AddProperty(prop)?;
    }
    u.ElementFromHandle(h)?
        .FindAllBuildCache(TreeScope_Subtree, &u.ControlViewCondition()?, &cache)
}
fn text(e: std::result::Result<BSTR, Error>) -> String {
    e.unwrap_or_default().to_string()
}
fn center(r: RECT) -> POINT {
    POINT {
        x: r.left.midpoint(r.right),
        y: r.top.midpoint(r.bottom),
    }
}
fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
impl Engine {
    pub fn new(h: HWND, real: bool) -> Self {
        let token = if real { "session".into() } else { token(h) };
        Self {
            h,
            real,
            token,
            found: None,
        }
    }
    fn id(&self, role: &str, name: &str, aid: &str, native: usize, b: &RECT) -> String {
        let mut hash = DefaultHasher::new();
        (&self.token, role, native, aid).hash(&mut hash);
        if native == 0 {
            let r = rect(self.h);
            (name, b.left - r.left, b.top - r.top).hash(&mut hash)
        }
        format!("#{:010x}", hash.finish() & 0xffffffffff)
    }
    unsafe fn current_id(&self, e: &Element) -> Result<String> {
        Ok(self.id(
            kind(e.CurrentControlType()?.0),
            &text(e.CurrentName()),
            &text(e.CurrentAutomationId()),
            e.CurrentNativeWindowHandle().unwrap_or_default().0 as usize,
            &e.CurrentBoundingRectangle()?,
        ))
    }
    /// Visits visible controls of the window, its dialogs and its menus. Password fields are skipped.
    unsafe fn walk(
        &self,
        mut visit: impl FnMut(Element, &str, &str, &str, &str, RECT) -> bool,
    ) -> Result<()> {
        let u = uia()?;
        for w in vision::family(self.h) {
            let list = match controls(&u, w) {
                Ok(l) => l,
                Err(_) if w != self.h => continue,
                Err(e) => return Err(e),
            };
            for i in 0..list.Length()? {
                let Ok(e) = list.GetElement(i) else { continue };
                if e.CachedIsPassword().map_or(true, |v| v.as_bool())
                    || e.CachedIsOffscreen().map_or(true, |v| v.as_bool())
                {
                    continue;
                }
                let Ok(b) = e.CachedBoundingRectangle() else {
                    continue;
                };
                if b.right <= b.left || b.bottom <= b.top {
                    continue;
                }
                let (name, aid) = (text(e.CachedName()), text(e.CachedAutomationId()));
                let role = kind(e.CachedControlType().unwrap_or_default().0);
                let native = e.CachedNativeWindowHandle().unwrap_or_default().0 as usize;
                let id = self.id(role, &name, &aid, native, &b);
                if !visit(e, role, &name, &aid, &id, b) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    /// Chromium describes a page only after the first request, and it needs a moment.
    unsafe fn wake(&self) {
        if !class(self.h).starts_with("Chrome_WidgetWin") {
            return;
        }
        for _ in 0..10 {
            let (mut page, mut inside) = (false, 0);
            let done = self.walk(|_, role, _, _, _, _| {
                inside += page as i32;
                page |= role == "document";
                inside < 2
            });
            if done.is_err() || inside > 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
    unsafe fn inspect(&self, filter: &str) -> Answer {
        self.wake();
        let filter = filter.to_lowercase();
        let (mut items, mut more) = (Vec::new(), false);
        self.walk(|e, role, name, aid, id, _| {
            let hit = filter.is_empty()
                || [role, name, aid, id]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&filter));
            if hit && items.len() == LIST_LIMIT {
                more = true;
                return false;
            }
            if hit {
                let on = e.CachedIsEnabled().unwrap_or_default().as_bool();
                items.push(json!({"id":id,"role":role,"name":clip(name,160),"enabled":on}));
            }
            true
        })
        .map_err(|e| format!("UI Automation: {}", e.message()))?;
        let mut out = json!({"window":self.token,"controls":items,"truncated":more});
        if self.real {
            out["title"] = json!(title(self.h))
        }
        Ok(out)
    }
    unsafe fn control(&self, key: &str) -> std::result::Result<Spot, String> {
        let (mut found, mut twice) = (None, false);
        self.walk(|e, role, name, aid, id, _| {
            if key == id || (!key.starts_with('#') && name == key) {
                twice = found.is_some();
                let label = [name, aid, role]
                    .into_iter()
                    .find(|s| !s.trim().is_empty())
                    .unwrap_or(role);
                found = Some((e, id.to_owned(), clip(label.trim(), 60)));
            }
            !twice
        })
        .map_err(|e| format!("UI Automation: {}", e.message()))?;
        if twice {
            return Err("Several controls match. Use an exact ID from inspect.".into());
        }
        let (el, id, label) = found.ok_or("Control not found. Run inspect again.")?;
        if el.CurrentIsPassword().map_or(true, |v| v.as_bool())
            || !el.CurrentIsEnabled().unwrap_or_default().as_bool()
        {
            return Err("The control is disabled or protected.".into());
        }
        let at = center(
            el.CurrentBoundingRectangle()
                .map_err(|e| e.message().to_string())?,
        );
        Ok(Spot {
            el: Some(el),
            id,
            label,
            at,
        })
    }
    /// A place named by `control`, or by `x` and `y` in the picture identified by `view`.
    unsafe fn spot(&self, q: &Value, to: bool) -> std::result::Result<Option<Spot>, String> {
        let [c, x, y] = if to {
            ["to_control", "to_x", "to_y"]
        } else {
            ["control", "x", "y"]
        };
        if let Some(key) = q[c].as_str().filter(|k| !k.is_empty()) {
            return self.control(key).map(Some);
        }
        let (Some(x), Some(y)) = (q[x].as_f64(), q[y].as_f64()) else {
            return Ok(None);
        };
        let v = vision::view(self.h, self.real);
        if q["view"].as_str() != Some(&v.token) {
            return Err(
                "The window changed since that snapshot, or view is missing. Take a new snapshot."
                    .into(),
            );
        }
        let at = POINT {
            x: v.area.left + (x * v.k) as i32,
            y: v.area.top + (y * v.k) as i32,
        };
        if x < 0. || y < 0. || at.x >= v.area.right || at.y >= v.area.bottom {
            return Err("The point is outside the snapshot.".into());
        }
        Ok(Some(Spot {
            el: None,
            id: String::new(),
            label: format!("{x:.0}, {y:.0}"),
            at,
        }))
    }
    unsafe fn locate(&mut self, q: &Value) -> Answer {
        let op = q["action"].as_str().unwrap_or("");
        let a = self.spot(q, false)?;
        let b = self.spot(q, true)?;
        if op == "drag" && b.is_none() {
            return Err("drag needs to_control, or to_x and to_y.".into());
        }
        let a = match a {
            Some(a) => a,
            None if matches!(op, "type" | "key") => Spot {
                el: None,
                id: String::new(),
                label: String::new(),
                at: center(rect(self.h)),
            },
            None => return Err("Pass control, or x, y and view from a snapshot.".into()),
        };
        let r = if self.real {
            vision::view(self.h, true).area
        } else {
            rect(self.h)
        };
        let mut out = json!({"label":a.label,"x":a.at.x-r.left,"y":a.at.y-r.top,"w":r.right-r.left,"h":r.bottom-r.top});
        if let Some(b) = &b {
            out["x2"] = json!(b.at.x - r.left);
            out["y2"] = json!(b.at.y - r.top);
            if a.el.is_some() && b.el.is_some() {
                out["label"] = json!(format!("{} → {}", clip(&a.label, 24), clip(&b.label, 24)))
            }
        }
        self.found = Some((a, b));
        Ok(out)
    }
    unsafe fn near_password(&self, at: Option<POINT>) -> bool {
        let check = || -> Result<bool> {
            let u = uia()?;
            let only = u.CreatePropertyCondition(UIA_IsPasswordPropertyId, &VARIANT::from(true))?;
            for w in vision::family(self.h) {
                let list = u.ElementFromHandle(w)?.FindAll(TreeScope_Subtree, &only)?;
                for i in 0..list.Length()? {
                    let e = list.GetElement(i)?;
                    let r = e.CurrentBoundingRectangle()?;
                    let hit = match at {
                        Some(p) => {
                            (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
                        }
                        None => e.CurrentHasKeyboardFocus()?.as_bool(),
                    };
                    if hit {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        };
        check().unwrap_or(true)
    }
    unsafe fn act(&mut self, q: &Value) -> Answer {
        let op = q["action"].as_str().unwrap_or("").to_owned();
        let value = q["value"].as_str();
        let (a, b) = self.found.take().ok_or("Nothing was located.")?;
        let by_point = !q["x"].is_null() || a.el.is_some();
        if op == "type" {
            let at = by_point.then_some(a.at);
            if self.near_password(at) {
                return Err("Typing into a password field is not allowed.".into());
            }
        }
        if matches!(op.as_str(), "set" | "type" | "key")
            && value.is_none_or(|v| v.contains('\0') || (op != "set" && v.is_empty()))
        {
            return Err("This action needs value.".into());
        }
        let v = value.unwrap_or_default();
        let (h, real) = (self.h, self.real);
        let route = |r: &str| json!({"accepted":true,"route":r});
        let sent = if real { "input" } else { "message" };
        let res = match op.as_str() {
            "point" => Ok(json!({"accepted":true})),
            "double" => pointer::press(h, real, a.at, Press::Double).map(|_| route(sent)),
            "menu" => pointer::press(h, real, a.at, Press::Menu).map(|_| route(sent)),
            "drag" => pointer::drag(h, real, a.at, b.map_or(a.at, |b| b.at)).map(|_| route(sent)),
            "type" => pointer::type_text(h, real, by_point.then_some(a.at), v).map(|_| route(sent)),
            "key" => pointer::hotkey(h, real, v).map(|_| route(sent)),
            "click" => {
                let done = match &a.el {
                    Some(e) => self.click(e),
                    None if real => Ok(None),
                    // A click by coordinates can still land on a classic button.
                    None => pointer::child_at(h, a.at)
                        .and_then(|w| press(w))
                        .map(|done| done.then_some("win32")),
                };
                match done {
                    Ok(Some(r)) => Ok(route(r)),
                    Ok(None) => pointer::press(h, real, a.at, Press::Click).map(|_| route(sent)),
                    Err(e) => Err(e),
                }
            }
            "up" | "down" => {
                let up = op == "up";
                let scrolled = a.el.as_ref().is_some_and(|e| scroll(e, up).is_ok());
                if scrolled {
                    Ok(route("uia"))
                } else {
                    pointer::wheel(h, real, a.at, up).map(|_| route(sent))
                }
            }
            _ => {
                let Some(e) = &a.el else {
                    return Err("This action needs a control ID from inspect.".into());
                };
                match op.as_str() {
                    "read" => read(e).map(|t| json!({"text":clip(&t,8192)})),
                    "set" => self.set(e, &a.id, v),
                    "toggle" => self.toggle(e, &a.id),
                    "select" => self.select(e, &a.id),
                    "undo" => return self.undo(e, &q["undo"]),
                    _ => return Err("Unknown action.".into()),
                }
            }
        };
        res.map_err(|e| format!("The app did not accept the action: {}", e.message()))
    }
    /// The UIA proxies of classic EDIT and BUTTON may take keyboard focus.
    /// Their own window messages do the same without it.
    unsafe fn classic(&self, e: &Element) -> Option<HWND> {
        let w = e.CurrentNativeWindowHandle().ok()?;
        let own = !w.0.is_null() && vision::family(self.h).contains(&GetAncestor(w, GA_ROOT));
        own.then_some(w)
    }
    unsafe fn click(&self, e: &Element) -> Result<Option<&'static str>> {
        if let Some(w) = self.classic(e) {
            if press(w)? {
                return Ok(Some("win32"));
            }
        }
        // Classic menus: Invoke emulates the real mouse, a message to the menu window does not.
        // An item does not always say that it is classic, but the window under it does.
        let under = pointer::child_at(self.h, center(e.CurrentBoundingRectangle()?));
        if e.CurrentClassName()? == "#32768" || under.is_ok_and(|w| class(w) == "#32768") {
            return Ok(None);
        }
        // Invoke makes Chromium activate its window. A click message on the page does not.
        if class(self.h).starts_with("Chrome_WidgetWin") && !e.CurrentIsOffscreen()?.as_bool() {
            let w = pointer::child_at(self.h, center(e.CurrentBoundingRectangle()?));
            if w.is_ok_and(|w| class(w).starts_with("Chrome_RenderWidgetHost")) {
                return Ok(None);
            }
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            p.Invoke()?;
            return Ok(Some("uia"));
        }
        Ok(None)
    }
    unsafe fn set(&self, e: &Element, id: &str, new: &str) -> Result<Value> {
        let old = read(e).ok();
        let route = self.write(e, new)?;
        let mut out = json!({"accepted":true,"route":route});
        if let Some(old) = old.filter(|o| o.len() <= UNDO_LIMIT && new.len() <= UNDO_LIMIT) {
            let now = read(e).unwrap_or_default();
            out["undo"] = json!({"op":"set","control":id,"old":old,"new":new,"now":now});
        }
        Ok(out)
    }
    unsafe fn write(&self, e: &Element, new: &str) -> Result<&'static str> {
        if let Some(w) = self.classic(e) {
            let (class, style) = kind_of(w);
            if class == "edit" {
                if style & (ES_READONLY as u32 | ES_PASSWORD as u32) != 0 {
                    return Err(Error::from(E_ACCESSDENIED));
                }
                let text = wide(new);
                return match ask_window(w, WM_SETTEXT, 0, text.as_ptr() as isize)? {
                    0 => Err(Error::from(E_FAIL)),
                    _ => Ok("win32"),
                };
            }
        }
        e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?
            .SetValue(&BSTR::from(new))?;
        Ok("uia")
    }
    unsafe fn toggle(&self, e: &Element, id: &str) -> Result<Value> {
        if let Some((old, new)) = self.classic(e).map_or(Ok(None), |w| flip(w))? {
            return Ok(
                json!({"accepted":true,"route":"win32","undo":{"op":"toggle","control":id,"old":old,"new":new}}),
            );
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            let old = p.CurrentToggleState()?.0;
            p.Toggle()?;
            let new = p.CurrentToggleState()?.0;
            return Ok(
                json!({"accepted":true,"route":"uia","undo":{"op":"toggle","control":id,"old":old,"new":new}}),
            );
        }
        let p = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
            UIA_ExpandCollapsePatternId,
        )?;
        if p.CurrentExpandCollapseState()? == ExpandCollapseState_Expanded {
            p.Collapse()?
        } else {
            p.Expand()?
        }
        Ok(json!({"accepted":true,"route":"uia"}))
    }
    unsafe fn select(&self, e: &Element, id: &str) -> Result<Value> {
        let p =
            e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?;
        let previous = || -> Result<String> {
            let list = p
                .CurrentSelectionContainer()?
                .GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)?
                .GetCurrentSelection()?;
            if list.Length()? != 1 {
                return Err(Error::from(E_FAIL));
            }
            self.current_id(&list.GetElement(0)?)
        };
        let before = previous().ok().filter(|p| p != id);
        p.Select()?;
        let mut out = json!({"accepted":true,"route":"uia"});
        if let Some(before) = before {
            out["undo"] = json!({"op":"select","control":before,"new":id});
        }
        Ok(out)
    }
    /// Restores the previous state, but only if nobody changed it in the meantime.
    unsafe fn undo(&self, e: &Element, u: &Value) -> Answer {
        let fail = |e: Error| format!("Undo failed: {}", e.message());
        let changed = || "The control has changed since then. Undo would overwrite it.".to_owned();
        match u["op"].as_str().unwrap_or("") {
            "set" => {
                let now = read(e).map_err(fail)?;
                if u["new"] != now.as_str() && u["now"] != now.as_str() {
                    return Err(changed());
                }
                self.write(e, u["old"].as_str().unwrap_or(""))
                    .map_err(fail)?;
            }
            "toggle" => {
                let p = e
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .map_err(fail)?;
                let state = || p.CurrentToggleState().map(|s| s.0 as i64).map_err(fail);
                if u["new"].as_i64() != Some(state()?) {
                    return Err(changed());
                }
                for _ in 0..2 {
                    if u["old"].as_i64() == Some(state()?) {
                        break;
                    }
                    let done = self.classic(e).map_or(Ok(None), |w| flip(w));
                    if done.map_err(fail)?.is_none() {
                        p.Toggle().map_err(fail)?;
                    }
                }
            }
            "select" => {
                let now = self.control(u["new"].as_str().unwrap_or(""))?;
                let item = |e: &Element| {
                    e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                };
                let still = now.el.as_ref().is_some_and(|e| {
                    item(e).is_ok_and(|p| p.CurrentIsSelected().is_ok_and(|b| b.as_bool()))
                });
                if !still {
                    return Err(changed());
                }
                item(e).and_then(|p| p.Select()).map_err(fail)?;
            }
            _ => return Err("This action cannot be undone.".into()),
        }
        Ok(json!({"accepted":true,"undone":true}))
    }
    pub fn handle(&mut self, q: &Value) -> Answer {
        unsafe {
            if !self.real && IsIconic(self.h).as_bool() {
                return Err("The window is minimized. Ask the user to restore it.".into());
            }
            let flag = |k: &str, default| q[k].as_bool().unwrap_or(default);
            match q["cmd"].as_str().unwrap_or("") {
                "inspect" => self.inspect(q["filter"].as_str().unwrap_or("")),
                "locate" => self.locate(q),
                "act" => self.act(q),
                "snapshot" => {
                    let filter = q["filter"].as_str().unwrap_or("");
                    let text = flag("text", false) || !filter.is_empty();
                    vision::snapshot(self.h, self.real, flag("image", true), text, filter)
                        .map(|mut v| {
                            v["window"] = json!(self.token);
                            v
                        })
                        .map_err(|e| format!("Snapshot failed: {}", e.message()))
                }
                _ => Err("Unknown command.".into()),
            }
        }
    }
}
unsafe fn read(e: &Element) -> Result<String> {
    if let Ok(v) = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
        return Ok(v.CurrentValue()?.to_string());
    }
    if let Ok(t) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
        return Ok(t.DocumentRange()?.GetText(8192)?.to_string());
    }
    Ok(e.CurrentName()?.to_string())
}
unsafe fn scroll(e: &Element, up: bool) -> Result<()> {
    let by = if up {
        ScrollAmount_LargeDecrement
    } else {
        ScrollAmount_LargeIncrement
    };
    e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)?
        .Scroll(ScrollAmount_NoAmount, by)
}
unsafe fn kind_of(w: HWND) -> (String, u32) {
    let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
    (class(w).to_ascii_lowercase(), style)
}
pub unsafe fn ask_window(w: HWND, msg: u32, a: usize, b: isize) -> Result<usize> {
    let mut reply = 0;
    let sent = SendMessageTimeoutW(
        w,
        msg,
        WPARAM(a),
        LPARAM(b),
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        1500,
        Some(&mut reply),
    );
    if sent.0 == 0 {
        Err(Error::from(E_FAIL))
    } else {
        Ok(reply)
    }
}
/// Tells the parent that a classic button was clicked, as the button itself would.
unsafe fn notify(w: HWND) -> Result<bool> {
    let parent = GetParent(w)?;
    let id = GetDlgCtrlID(w);
    if !(1..=65535).contains(&id) || GetDlgItem(Some(parent), id)? != w {
        return Ok(false);
    }
    let l = LPARAM(w.0 as isize);
    PostMessageW(Some(parent), WM_COMMAND, WPARAM(id as usize), l)?;
    Ok(true)
}
/// Clicks a classic push button or check box. Returns false for everything else.
unsafe fn press(w: HWND) -> Result<bool> {
    let (class, style) = kind_of(w);
    if class != "button" || !IsWindowEnabled(w).as_bool() {
        return Ok(false);
    }
    if (style & 15) as i32 <= BS_DEFPUSHBUTTON {
        return notify(w);
    }
    Ok(flip(w)?.is_some())
}
/// Moves a classic check box to its next state. Returns the old and the new state.
unsafe fn flip(w: HWND) -> Result<Option<(i32, i32)>> {
    let (class, style) = kind_of(w);
    let states = match (style & 15) as i32 {
        BS_AUTOCHECKBOX => 2,
        BS_AUTO3STATE => 3,
        _ => return Ok(None),
    };
    if class != "button" {
        return Ok(None);
    }
    const GET: u32 = 0xF0; // BM_GETCHECK
    let old = ask_window(w, GET, 0, 0)? as i32;
    let new = (old + 1) % states;
    ask_window(w, GET + 1, new as usize, 0)?;
    notify(w)?;
    Ok(Some((old, new)))
}
