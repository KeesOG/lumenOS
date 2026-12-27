//! The kernel's Industrial I/O interface (Documentation/ABI/testing/sysfs-bus-iio): an accelerometer is a device
//! under `/sys/bus/iio/devices` with `in_accel_{x,y,z}_raw`; value = (raw + offset) × scale in m/s², turned into
//! the phone's axes by the device tree's mount matrix (`in_accel_mount_matrix` or `mount_matrix`).

use crate::{Gravity, Motion, checked};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const ROOT: &str = "/sys/bus/iio/devices";

pub struct Iio {
    dir: PathBuf,
    /// The three axes' `raw` files, kept open: the kernel makes a new reading for each read from the start.
    raw: [std::fs::File; 3],
    scale: [f32; 3],
    offset: [f32; 3],
    /// Rows: the phone's x, y, z from the sensor's.
    matrix: [[f32; 3]; 3],
    period: Duration,
}

const AXES: [&str; 3] = ["x", "y", "z"];

fn number(path: &Path) -> Option<f32> {
    parse(&std::fs::read(path).ok()?)
}

fn parse(text: &[u8]) -> Option<f32> {
    std::str::from_utf8(text).ok()?.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

/// The number in an open file, read from its start.
fn again(f: &std::fs::File) -> Option<f32> {
    use std::os::unix::fs::FileExt;
    let mut b = [0u8; 32];
    let n = f.read_at(&mut b, 0).ok()?;
    parse(b.get(..n)?)
}

fn period_of(rate: u32) -> Duration {
    Duration::from_micros(1_000_000 / u64::from(rate.max(1)))
}

/// `x1, y1, z1; x2, y2, z2; x3, y3, z3` (the ABI's mount matrix), each row one of the phone's axes.
pub fn parse_matrix(text: &str) -> Option<[[f32; 3]; 3]> {
    let mut m = [[0.0; 3]; 3];
    let mut rows = text.trim().split(';');
    for row in &mut m {
        let mut cols = rows.next()?.split(',');
        for v in row.iter_mut() {
            *v = cols.next()?.trim().parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() <= 1.0)?;
        }
        if cols.next().is_some() {
            return None;
        }
    }
    rows.next().is_none().then_some(m)
}

impl Iio {
    /// The first accelerometer under `root`.
    pub fn find(root: &Path, rate: u32) -> Result<Iio, String> {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
            .map_err(|e| format!("{}: {e}", root.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|d| d.join("in_accel_x_raw").exists())
            .collect();
        dirs.sort();
        let dir = dirs.into_iter().next().ok_or("no accelerometer")?;
        let per_axis = |name: &str, i: usize| {
            number(&dir.join(format!("in_accel_{}_{name}", AXES.get(i).copied().unwrap_or("x"))))
                .or_else(|| number(&dir.join(format!("in_accel_{name}"))))
        };
        let mut scale = [0.0; 3];
        let mut offset = [0.0; 3];
        for i in 0..3 {
            let s = per_axis("scale", i).ok_or_else(|| format!("{}: no scale", dir.display()))?;
            if let Some(v) = scale.get_mut(i) {
                *v = s;
            }
            if let Some(v) = offset.get_mut(i) {
                *v = per_axis("offset", i).unwrap_or(0.0);
            }
        }
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let matrix = ["in_accel_mount_matrix", "mount_matrix"]
            .iter()
            .find_map(|f| std::fs::read_to_string(dir.join(f)).ok())
            .map_or(Some(identity), |t| parse_matrix(&t))
            .ok_or_else(|| format!("{}: a mount matrix that is none", dir.display()))?;
        let open = |axis: &str| {
            let p = dir.join(format!("in_accel_{axis}_raw"));
            std::fs::File::open(&p).map_err(|e| format!("{}: {e}", p.display()))
        };
        let raw = [open("x")?, open("y")?, open("z")?];
        let period = period_of(rate);
        Ok(Iio { dir, raw, scale, offset, matrix, period })
    }

    /// One reading now.
    pub fn read(&self) -> Result<Gravity, String> {
        let g = self.raw()?;
        checked(g).ok_or_else(|| format!("not a reading: {g:?}"))
    }

    fn raw(&self) -> Result<Gravity, String> {
        let mut s = [0.0; 3];
        for (i, v) in s.iter_mut().enumerate() {
            let raw = self.raw.get(i).and_then(again).ok_or("unreadable")?;
            *v = (raw + self.offset.get(i).copied().unwrap_or(0.0)) * self.scale.get(i).copied().unwrap_or(0.0);
        }
        Ok(self.matrix.map(|row| row.iter().zip(s).map(|(m, v)| m * v).sum()))
    }
}

impl Motion for Iio {
    fn name(&self) -> String {
        format!("iio {}", self.dir.display())
    }
    fn set_rate(&mut self, rate: u32) -> Result<(), String> {
        self.period = period_of(rate);
        Ok(())
    }
    fn next(&mut self) -> Result<Gravity, String> {
        // One out of range (a knock, a driver waking up) is passed over, as the maker's modules' are.
        loop {
            std::thread::sleep(self.period);
            if let Some(g) = checked(self.raw()?) {
                return Ok(g);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_matrices_parse_and_broken_ones_do_not() {
        assert_eq!(
            parse_matrix("0, 1, 0; -1, 0, 0; 0, 0, 1\n"),
            Some([[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]])
        );
        for bad in [
            "",
            "1,0,0",
            "1,0,0;0,1,0",
            "1,0,0;0,1,0;0,0,1;1,0,0",
            "1,0;0,1,0;0,0,1",
            "1,0,0,0;0,1,0;0,0,1",
            "x,0,0;0,1,0;0,0,1",
            "9,0,0;0,1,0;0,0,1",
            "NaN,0,0;0,1,0;0,0,1",
        ] {
            assert_eq!(parse_matrix(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn an_accelerometer_is_found_scaled_and_turned() {
        let root = std::env::temp_dir().join(format!("lumen-iio-{}", std::process::id()));
        let adc = root.join("iio:device0");
        let acc = root.join("iio:device1");
        std::fs::create_dir_all(&adc).unwrap();
        std::fs::create_dir_all(&acc).unwrap();
        std::fs::write(adc.join("in_voltage0_raw"), "100").unwrap();
        for (a, raw) in [("x", "10"), ("y", "-1000"), ("z", "5")] {
            std::fs::write(acc.join(format!("in_accel_{a}_raw")), raw).unwrap();
        }
        std::fs::write(acc.join("in_accel_scale"), "0.0098").unwrap();
        // The sensor lies turned a quarter: the phone's y is the sensor's -y... as the board says.
        std::fs::write(acc.join("in_accel_mount_matrix"), "1, 0, 0; 0, -1, 0; 0, 0, 1").unwrap();
        let s = Iio::find(&root, 30).unwrap();
        assert_eq!(s.dir, acc);
        let g = s.read().unwrap();
        assert!((g[0] - 0.098).abs() < 1e-4 && (g[1] - 9.8).abs() < 1e-4 && (g[2] - 0.049).abs() < 1e-4, "{g:?}");
        std::fs::write(acc.join("in_accel_y_raw"), "garbage").unwrap();
        assert!(s.read().is_err());
        std::fs::write(acc.join("in_accel_mount_matrix"), "1, 0; 0").unwrap();
        assert!(Iio::find(&root, 30).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
