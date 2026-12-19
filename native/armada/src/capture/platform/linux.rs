use super::{Frame, check_size};
use rune_dbus::{Connection, MatchRule, ObjectPath, Value, VarDict};
use std::{error::Error, io::Read, time::Duration};
use x11rb::connection::Connection as _;
use x11rb::protocol::{
    composite::ConnectionExt as _,
    xproto::{AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, Window},
};
use x11rb::rust_connection::RustConnection;

const BUS: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Screenshot";
const REQUEST: &str = "org.freedesktop.portal.Request";
const RPC: Duration = Duration::from_secs(5);
type Failure = Box<dyn Error>;

pub fn portal() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
}

pub fn choose(cancel: std::io::PipeReader) -> Result<Option<Frame>, Failure> {
    use std::os::fd::AsFd;
    let conn = Connection::session_timeout(RPC)?;
    let version: Value = conn.call(
        Some(BUS),
        PATH,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(INTERFACE, "version"),
        RPC,
    )?;
    if version.as_u32().unwrap_or(0) < 2 {
        return Err("An interactive screenshot portal is required.".into());
    }
    let owner: String = conn.call(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "GetNameOwner",
        &(BUS,),
        RPC,
    )?;
    let token = format!("armada_{}", uuid::Uuid::new_v4().simple());
    let unique = conn
        .unique_name()
        .ok_or("Missing session bus name.")?
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("{PATH}/request/{unique}/{token}");
    // A desktop can send the screenshot response before the method call returns.
    let rule = MatchRule::signal()
        .sender(&owner)
        .path(&path)
        .interface(REQUEST)
        .member("Response");
    let subscription = conn.subscribe(rule, RPC)?;
    let options = VarDict::from([
        ("handle_token".into(), Value::from(token)),
        ("interactive".into(), Value::from(true)),
    ]);
    let handle: ObjectPath = conn.call(
        Some(&owner),
        PATH,
        Some(INTERFACE),
        "Screenshot",
        &("", options),
        RPC,
    )?;
    if handle.as_str() != path {
        return Err("The desktop returned an unexpected request.".into());
    }
    let signal = conn.wait_signal(
        subscription,
        Some(Duration::from_secs(120)),
        Some(cancel.as_fd()),
    );
    if signal.is_err() {
        let _ = conn.call::<_, ()>(Some(&owner), &path, Some(REQUEST), "Close", &(), RPC);
    }
    let (code, fields) = signal?.decode_body::<(u32, VarDict)>()?;
    match code {
        0 => (),
        1 => return Ok(None),
        _ => return Err("The desktop declined the capture.".into()),
    }
    let uri = fields
        .get("uri")
        .and_then(Value::as_str)
        .ok_or("No screenshot file.")?;
    read_image(uri).map(Some)
}

fn read_image(uri: &str) -> Result<Frame, Failure> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let path = rune_transfer::clipboard::uri_list::file_path(uri.as_bytes())
        .ok_or("Expected a local screenshot.")?;
    let file = std::fs::File::open(path)?;
    let stat = file.metadata()?;
    if !stat.is_file() || stat.len() > LIMIT {
        return Err("Invalid or oversized screenshot.".into());
    }
    let mut bytes = Vec::with_capacity(stat.len() as usize);
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != stat.len()
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.len() < 24
    {
        return Err("Invalid screenshot image.".into());
    }
    let dimension = |i| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    check_size(dimension(16), dimension(20))?;
    let (width, height, rgba) =
        rune_image::png_rgba_bytes(&bytes).ok_or("Could not decode screenshot.")?;
    Ok(Frame {
        width,
        height,
        rgba,
        app: "Desktop".into(),
        title: String::new(),
    })
}

fn property(conn: &RustConnection, window: Window, atom: &[u8]) -> Option<Vec<u8>> {
    let atom = conn.intern_atom(true, atom).ok()?.reply().ok()?.atom;
    if atom == 0 {
        return None;
    }
    let value = conn
        .get_property(false, window, atom, AtomEnum::ANY, 0, 1024)
        .ok()?
        .reply()
        .ok()?
        .value;
    (!value.is_empty()).then_some(value)
}

fn focus(conn: &RustConnection) -> Result<Window, Failure> {
    let mut window = conn.get_input_focus()?.reply()?.focus;
    for _ in 0..32 {
        if window <= 1 || conn.setup().roots.iter().any(|s| s.root == window) {
            break;
        }
        let tree = conn.query_tree(window)?.reply()?;
        if tree.parent == tree.root || property(conn, window, b"WM_STATE").is_some() {
            return Ok(window);
        }
        window = tree.parent;
    }
    Err("Focus a window to capture it.".into())
}

pub fn focused() -> Result<Frame, Failure> {
    let (conn, _) = x11rb::connect(None)?;
    let window = focus(&conn)?;
    let app = property(&conn, window, b"WM_CLASS")
        .map(|b| {
            let class = b
                .split(|v| *v == 0)
                .rfind(|p| !p.is_empty())
                .unwrap_or_default();
            String::from_utf8_lossy(class).into_owned()
        })
        .unwrap_or_default();
    let title = property(&conn, window, b"_NET_WM_NAME")
        .or_else(|| property(&conn, window, b"WM_NAME"))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let geometry = conn.get_geometry(window)?.reply()?;
    let width = u32::from(geometry.width);
    let height = u32::from(geometry.height);
    check_size(width, height)?;
    let attributes = conn.get_window_attributes(window)?.reply()?;
    let setup = conn.setup();
    let visual = setup
        .roots
        .iter()
        .find(|r| r.root == geometry.root)
        .and_then(|s| s.allowed_depths.iter().find(|d| d.depth == geometry.depth))
        .and_then(|d| d.visuals.iter().find(|v| v.visual_id == attributes.visual))
        .ok_or("Unknown display format.")?;
    if !setup
        .pixmap_formats
        .iter()
        .any(|f| f.depth == geometry.depth && f.bits_per_pixel == 32)
        || (visual.red_mask, visual.green_mask, visual.blue_mask) != (0xff0000, 0xff00, 0xff)
    {
        return Err("Unsupported display format.".into());
    }
    // Prefer the window's own surface on composited desktops, including covered pixels.
    let surface = conn.generate_id()?;
    let composited = conn
        .composite_query_version(0, 4)
        .ok()
        .is_some_and(|c| c.reply().is_ok())
        && conn
            .composite_name_window_pixmap(window, surface)?
            .check()
            .is_ok();
    let drawable = if composited { surface } else { window };
    if focus(&conn)? != window {
        return Err("The active window changed. Try again.".into());
    }
    let mut rgba = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            drawable,
            0,
            0,
            geometry.width,
            geometry.height,
            u32::MAX,
        )?
        .reply()?
        .data;
    if rgba.len() != (width * height * 4) as usize {
        return Err("Incomplete screenshot.".into());
    }
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if setup.image_byte_order == ImageOrder::LSB_FIRST {
            pixel.swap(0, 2);
        } else {
            pixel.rotate_left(1);
        }
        pixel[3] = 255;
    }
    Ok(Frame {
        app,
        title,
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_images_must_be_local_bounded_png_files_and_remain_owned_by_the_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test shot.png");
        let uri = format!("file://{}/test%20shot.png", dir.path().display());
        let mut png = rune::encode_png_rgba8(1, 1, &[17, 42, 19, 255]).unwrap();
        std::fs::write(&file, &png).unwrap();
        assert_eq!(read_image(&uri).unwrap().rgba, [17, 42, 19, 255]);
        assert!(file.exists());
        png[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        std::fs::write(&file, png).unwrap();
        assert!(read_image(&uri).is_err());
        assert!(read_image("file://server/shot.png").is_err());
    }
}
