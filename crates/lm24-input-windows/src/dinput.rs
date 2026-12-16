//! DirectInput 5 by hand (no dependencies): only the calls `keydll.dll` makes, plus reading the 8
//! axes and 128 buttons. The vtable indices and GUIDs are those of `dinput.h`, checked against a
//! real wheel.

use crate::Reading;
use std::ffi::c_void;
use std::mem::{size_of, transmute};
use std::ptr::{null, null_mut};

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Guid(u32, u16, u16, [u8; 8]);

const fn dinput_guid(a: u32) -> Guid {
    Guid(a, 0xc9f3, 0x11cf, [0xbf, 0xc7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00])
}
const fn effect_guid(a: u32) -> Guid {
    Guid(a, 0x8e33, 0x11d0, [0x9a, 0xd0, 0x00, 0xa0, 0xc9, 0xa0, 0x6e, 0x35])
}

const IID_DEVICE2A: Guid =
    Guid(0x5944_e682, 0xc92e, 0x11cf, [0xbf, 0xc7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00]);
pub const GUID_SQUARE: Guid = effect_guid(0x1354_1c22);
pub const GUID_SPRING: Guid = effect_guid(0x1354_1c27);
pub const GUID_FRICTION: Guid = effect_guid(0x1354_1c2a);

/// Object GUIDs, in the axis order of `DIJOYSTATE` (two sliders), and the hat's.
static AXES: [Guid; 8] = [
    dinput_guid(0xa36d_02e0), // X
    dinput_guid(0xa36d_02e1), // Y
    dinput_guid(0xa36d_02e2), // Z
    dinput_guid(0xa36d_02f4), // Rx
    dinput_guid(0xa36d_02f5), // Ry
    dinput_guid(0xa36d_02e3), // Rz
    dinput_guid(0xa36d_02e4), // slider
    dinput_guid(0xa36d_02e4), // slider
];
static HAT: Guid = dinput_guid(0xa36d_02f2);

#[repr(C)]
struct FormatObject {
    guid: *const Guid,
    ofs: u32,
    kind: u32,
    flags: u32,
}

#[repr(C)]
struct DataFormat {
    size: u32,
    obj_size: u32,
    flags: u32,
    data_size: u32,
    n: u32,
    objects: *const FormatObject,
}

/// The block filled by `GetDeviceState` (the beginning of `DIJOYSTATE2`).
#[repr(C)]
struct Raw {
    axes: [i32; 8],
    pov: [u32; 4],
    buttons: [u8; 128],
}

#[repr(C)]
struct InstanceA {
    size: u32,
    instance: Guid,
    product: Guid,
    kind: u32,
    instance_name: [u8; 260],
    product_name: [u8; 260],
    ff: Guid,
    page: u16,
    usage: u16,
}

#[repr(C)]
struct Header {
    size: u32,
    header: u32,
    obj: u32,
    how: u32,
}

#[repr(C)]
struct PropInterval {
    h: Header,
    min: i32,
    max: i32,
}

#[repr(C)]
struct PropDword {
    h: Header,
    v: u32,
}

#[repr(C)]
#[derive(Default)]
struct Capabilities {
    size: u32,
    flags: u32,
    kind: u32,
    axes: u32,
    buttons: u32,
    povs: u32,
    ff: [u32; 5],
}

#[repr(C)]
struct DiEffect {
    size: u32,
    flags: u32,
    duration: u32,
    sample: u32,
    gain: u32,
    trigger: u32,
    replay: u32,
    n_axes: u32,
    axes: *mut u32,
    direction: *mut i32,
    envelope: *mut c_void,
    cb: u32,
    params: *mut c_void,
}

/// `DICONDITION`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Condition {
    pub offset: i32,
    pub positive: i32,
    pub negative: i32,
    pub saturation: [u32; 2],
    pub dead: i32,
}

/// `DIPERIODIC`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Periodic {
    pub magnitude: u32,
    pub offset: i32,
    pub phase: u32,
    pub period_us: u32,
}

#[link(name = "dinput", kind = "raw-dylib")]
extern "system" {
    fn DirectInputCreateA(h: *mut c_void, version: u32, out: *mut *mut c_void, outside: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExA(
        ex: u32, class: *const u8, name: *const u8, style: u32, x: i32, y: i32, l: i32, a: i32,
        parent: *mut c_void, menu: *mut c_void, inst: *mut c_void, p: *mut c_void,
    ) -> *mut c_void;
    fn DestroyWindow(h: *mut c_void) -> i32;
    fn PeekMessageA(m: *mut Message, h: *mut c_void, a: u32, b: u32, take: u32) -> i32;
    fn DispatchMessageA(m: *const Message) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(name: *const u8) -> *mut c_void;
}

#[repr(C)]
struct Message {
    hwnd: *mut c_void,
    msg: u32,
    w: usize,
    l: isize,
    t: u32,
    x: i32,
    y: i32,
    private: u32,
}

/// Function `i` of a COM object's vtable.
unsafe fn method(obj: *mut c_void, i: usize) -> *const c_void {
    unsafe { *(*(obj as *const *const *const c_void)).add(i) }
}

macro_rules! with {
    ($obj:expr, $i:expr $(, $v:expr => $t:ty)*) => {{
        let f: unsafe extern "system" fn(*mut c_void $(, $t)*) -> i32 = transmute(method($obj, $i));
        f($obj $(, $v)*)
    }};
}

/// A window that is never shown: DirectInput grants exclusive mode only with a window of the
/// process.
pub struct HiddenWindow(*mut c_void);

impl HiddenWindow {
    pub fn new() -> Option<Self> {
        // `WS_POPUP` without `WS_VISIBLE`.
        let h = unsafe {
            CreateWindowExA(
                0, c"STATIC".as_ptr().cast(), c"lm24 steering wheel".as_ptr().cast(), 0x8000_0000, 0, 0, 0, 0,
                null_mut(), null_mut(), GetModuleHandleA(null()), null_mut(),
            )
        };
        (!h.is_null()).then_some(HiddenWindow(h))
    }

    /// Dispatches the pending messages.
    pub fn serve(&self) {
        unsafe {
            let mut m: Message = std::mem::zeroed();
            while PeekMessageA(&mut m, null_mut(), 0, 0, 1) != 0 {
                DispatchMessageA(&m);
            }
        }
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

/// A device that was found.
#[derive(Clone)]
pub struct Found {
    guid: Guid,
    pub name: String,
    pub vendor: u16,
    pub product: u16,
}

/// DirectInput itself (`IDirectInputA`).
pub struct DirectInput(*mut c_void);

impl DirectInput {
    pub fn new() -> Result<Self, i32> {
        let mut p = null_mut();
        let hr = unsafe { DirectInputCreateA(GetModuleHandleA(null()), 0x500, &mut p, null_mut()) };
        if hr < 0 || p.is_null() { Err(hr) } else { Ok(DirectInput(p)) }
    }

    /// The connected game controllers (class `4` and flag `1`, as in `FUN_1002b410`).
    pub fn devices(&self) -> Vec<Found> {
        unsafe extern "system" fn join(i: *const InstanceA, ctx: *mut c_void) -> i32 {
            let (i, v) = unsafe { (&*i, &mut *(ctx as *mut Vec<Found>)) };
            let end = i.product_name.iter().position(|&c| c == 0).unwrap_or(260);
            v.push(Found {
                guid: i.instance,
                name: i.product_name[..end].iter().map(|&c| c as char).collect(),
                // `guidProduct` of a HID: `PPPPVVVV-0000-0000-0000-504944564944` ("PIDVID").
                vendor: i.product.0 as u16,
                product: (i.product.0 >> 16) as u16,
            });
            1
        }
        let mut v: Vec<Found> = Vec::new();
        type Join = unsafe extern "system" fn(*const InstanceA, *mut c_void) -> i32;
        unsafe {
            with!(self.0, 4, 4 => u32, join as Join => Join,
                &mut v as *mut _ as *mut c_void => *mut c_void, 1 => u32);
        }
        v
    }

    /// Opens the device. `Err` carries the step that failed.
    pub fn open(&self, a: &Found, window: &HiddenWindow) -> Result<Device, (&'static str, i32)> {
        let run_step = |name, hr: i32| if hr < 0 { Err((name, hr)) } else { Ok(()) };
        unsafe {
            let mut base: *mut c_void = null_mut();
            run_step("CreateDevice", with!(self.0, 3, &a.guid => *const Guid, &mut base => *mut *mut c_void, null_mut() => *mut c_void))?;
            let mut p: *mut c_void = null_mut();
            let hr = with!(base, 0, &IID_DEVICE2A => *const Guid, &mut p => *mut *mut c_void);
            with!(base, 2);
            run_step("IDirectInputDevice2A", hr)?;
            let mut d = Device { p, exclusive: false, has_engine: false, centering: None };
            d.format().map_err(|hr| ("SetDataFormat", hr))?;
            // Opened for reading only: 10 = shared + background. The DLL's exclusive mode (9) is
            // requested only while the wheel is driving ([`Device::take_motor`]).
            run_step("SetCooperativeLevel", with!(p, 13, window.0 => *mut c_void, SHARED => u32))?;
            let mut c = Capabilities { size: size_of::<Capabilities>() as u32, ..Default::default() };
            let hr = with!(p, 3, &mut c => *mut Capabilities);
            d.has_engine = hr >= 0 && c.flags & 0x100 != 0; // `DIDC_FORCEFEEDBACK`
            for i in 0..8u32 {
                let mut r = PropInterval {
                    h: Header { size: size_of::<PropInterval>() as u32, header: 16, obj: i * 4, how: 1 },
                    min: -0xfff,
                    max: 0xfff,
                };
                // An axis the device does not have refuses the range: it stays at 0.
                with!(p, 6, 4 => usize, &mut r as *mut _ as *mut c_void => *mut c_void);
            }
            run_step("Acquire", with!(p, 7))?;
            Ok(d)
        }
    }
}

impl Drop for DirectInput {
    fn drop(&mut self) {
        unsafe { with!(self.0, 2) };
    }
}

/// An open device (`IDirectInputDevice2A`).
pub struct Device {
    p: *mut c_void,
    exclusive: bool,
    has_engine: bool,
    /// The system centering as it was before the motor was taken.
    centering: Option<u32>,
}

/// `DISCL_NONEXCLUSIVE | DISCL_BACKGROUND` and `DISCL_EXCLUSIVE | DISCL_BACKGROUND`.
const SHARED: u32 = 10;
const EXCLUSIVE: u32 = 9;
/// `DIPROP_AUTOCENTER`.
const CENTERING: usize = 9;

impl Device {
    unsafe fn format(&mut self) -> Result<(), i32> {
        const OPTIONAL_ANY: u32 = 0x80ff_ff00; // `DIDFT_OPTIONAL | DIDFT_ANYINSTANCE`
        let mut o: Vec<FormatObject> = Vec::with_capacity(140);
        for (i, g) in AXES.iter().enumerate() {
            o.push(FormatObject { guid: g, ofs: i as u32 * 4, kind: OPTIONAL_ANY | 3, flags: 0x100 });
        }
        for i in 0..4 {
            o.push(FormatObject { guid: &HAT, ofs: 32 + i * 4, kind: OPTIONAL_ANY | 0x10, flags: 0 });
        }
        for i in 0..128 {
            o.push(FormatObject { guid: null(), ofs: 48 + i, kind: OPTIONAL_ANY | 0xc, flags: 0 });
        }
        let f = DataFormat {
            size: size_of::<DataFormat>() as u32,
            obj_size: size_of::<FormatObject>() as u32,
            flags: 1, // `DIDF_ABSAXIS`
            data_size: size_of::<Raw>() as u32,
            n: o.len() as u32,
            objects: o.as_ptr(),
        };
        let hr = unsafe { with!(self.p, 11, &f => *const DataFormat) };
        if hr < 0 { Err(hr) } else { Ok(()) }
    }

    /// Does the device have a motor (`DIDC_FORCEFEEDBACK`)?
    pub fn has_engine(&self) -> bool {
        self.has_engine
    }

    /// Is the motor ours ([`Self::take_motor`])?
    pub fn exclusive(&self) -> bool {
        self.exclusive
    }

    fn property(v: u32) -> PropDword {
        PropDword {
            h: Header { size: size_of::<PropDword>() as u32, header: 16, obj: 0, how: 0 },
            v,
        }
    }

    /// Switches to exclusive mode with the system centering off (`FUN_10001780` of the DLL). `Err`:
    /// another program holds the wheel; it stays shared, without forces.
    pub fn take_motor(&mut self, window: &HiddenWindow) -> Result<(), i32> {
        if self.exclusive {
            return Ok(());
        }
        unsafe {
            with!(self.p, 8);
            let mut hr = with!(self.p, 13, window.0 => *mut c_void, EXCLUSIVE => u32);
            if hr >= 0 {
                let mut v = Self::property(0);
                let read = with!(self.p, 5, CENTERING => usize, &mut v as *mut _ as *mut c_void => *mut c_void);
                self.centering = (read >= 0).then_some(v.v);
                let mut v = Self::property(0);
                with!(self.p, 6, CENTERING => usize, &mut v as *mut _ as *mut c_void => *mut c_void);
                hr = with!(self.p, 7);
                self.exclusive = true;
            }
            if hr < 0 {
                self.release_motor(window);
                return Err(hr);
            }
            Ok(())
        }
    }

    /// Gives the motor back to the system: stops everything, restores the centering and returns to
    /// shared mode, in which the game only reads. The effects must be dropped first.
    pub fn release_motor(&mut self, window: &HiddenWindow) {
        unsafe {
            if self.exclusive {
                with!(self.p, 22, 1 => u32); // `SendForceFeedbackCommand(DISFFC_RESET)`
            }
            with!(self.p, 8);
            if let Some(v) = self.centering.take() {
                let mut v = Self::property(v);
                with!(self.p, 6, CENTERING => usize, &mut v as *mut _ as *mut c_void => *mut c_void);
            }
            with!(self.p, 13, window.0 => *mut c_void, SHARED => u32);
            with!(self.p, 7);
        }
        self.exclusive = false;
    }

    /// Reads the state; if the device was lost, tries to acquire it again. `Err` = no answer.
    pub fn read(&self) -> Result<Reading, i32> {
        unsafe {
            let mut b: Raw = std::mem::zeroed();
            with!(self.p, 25); // `Poll`
            let mut hr = with!(self.p, 9, size_of::<Raw>() as u32 => u32, &mut b => *mut Raw);
            if hr < 0 {
                with!(self.p, 7);
                hr = with!(self.p, 9, size_of::<Raw>() as u32 => u32, &mut b => *mut Raw);
            }
            if hr < 0 {
                return Err(hr);
            }
            Ok(Reading {
                axes: b.axes,
                // A centered hat has `0xFFFF` in its low word.
                pov: b.pov.map(|v| if v & 0xffff == 0xffff { -1 } else { v as i32 }),
                buttons: b.buttons.map(|v| v & 0x80 != 0),
            })
        }
    }

    /// Builds an effect on one axis (X), like `FUN_10001300`.
    pub fn effect<P: Copy>(&self, guid: &Guid, mut params: P) -> Result<Effect, i32> {
        let (mut axes, mut direction, mut p) = ([0u32; 1], [0i32; 1], null_mut());
        let e = describe(&mut axes, &mut direction, &mut params);
        let hr = unsafe {
            with!(self.p, 18, guid => *const Guid, &e => *const DiEffect, &mut p => *mut *mut c_void, null_mut() => *mut c_void)
        };
        if hr < 0 || p.is_null() { Err(hr) } else { Ok(Effect(p)) }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            if self.exclusive {
                with!(self.p, 22, 1 => u32);
            }
            with!(self.p, 8);
            with!(self.p, 2);
        }
    }
}

fn describe<P>(axes: &mut [u32; 1], direction: &mut [i32; 1], params: &mut P) -> DiEffect {
    DiEffect {
        size: size_of::<DiEffect>() as u32,
        flags: 0x12,
        duration: u32::MAX,
        sample: 0,
        gain: 10_000,
        trigger: u32::MAX,
        replay: 0,
        n_axes: 1,
        axes: axes.as_mut_ptr(),
        direction: direction.as_mut_ptr(),
        envelope: null_mut(),
        cb: size_of::<P>() as u32,
        params: params as *mut P as *mut c_void,
    }
}

/// An effect that was built; dropping it stops and releases it (like `_key_exitDI`).
pub struct Effect(*mut c_void);

impl Effect {
    /// `SetParameters(0x100)`: only the parameters specific to the effect.
    pub fn change<P: Copy>(&self, mut params: P) -> i32 {
        let (mut axes, mut direction) = ([0u32; 1], [0i32; 1]);
        let e = describe(&mut axes, &mut direction, &mut params);
        unsafe { with!(self.0, 6, &e => *const DiEffect, 0x100 => u32) }
    }
    pub fn play(&self) -> i32 {
        unsafe { with!(self.0, 7, 1 => u32, 0 => u32) }
    }
    pub fn to(&self) -> i32 {
        unsafe { with!(self.0, 8) }
    }
}

impl Drop for Effect {
    fn drop(&mut self) {
        self.to();
        unsafe { with!(self.0, 2) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a wheel connected (by hand, `--ignored`): takes and releases the motor without building
    /// any effect (the wheel does not move), and reading always works.
    #[test]
    #[ignore]
    fn engine_takes_if_and_returns_if() {
        let window = HiddenWindow::new().unwrap();
        let di = DirectInput::new().unwrap();
        for a in di.devices() {
            if !lm24_engine::input::is_steering_wheel(Some(a.vendor), Some(&a.name)) {
                continue;
            }
            let mut v = di.open(&a, &window).unwrap();
            let state = |v: &Device, name: &str| {
                let mut e = 0u32;
                let hr = unsafe { with!(v.p, 21, &mut e => *mut u32) };
                println!("{name}: exclusive {} state {hr:#x} {e:#x} reads {}", v.exclusive, v.read().is_ok());
                assert!(v.read().is_ok());
            };
            println!("{}: motor {}", a.name, v.has_engine());
            state(&v, "open");
            for _ in 0..3 {
                println!("take {:x?}, centering before {:?}", v.take_motor(&window), v.centering);
                state(&v, "acquired");
                assert!(v.exclusive());
                v.release_motor(&window);
                state(&v, "released");
                assert!(!v.exclusive());
            }
        }
    }

    /// The 64-bit sizes of the `dinput.h` structures (a misplaced field gives `E_INVALIDARG`).
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn structure_sizes() {
        assert_eq!(size_of::<FormatObject>(), 24);
        assert_eq!(size_of::<DataFormat>(), 32);
        assert_eq!(size_of::<InstanceA>(), 580);
        assert_eq!(size_of::<Capabilities>(), 44);
        assert_eq!(size_of::<PropInterval>(), 24);
        assert_eq!(size_of::<DiEffect>(), 72);
        assert_eq!(size_of::<Condition>(), 24);
        assert_eq!(size_of::<Periodic>(), 16);
        assert_eq!(size_of::<Raw>(), 176);
    }
}
