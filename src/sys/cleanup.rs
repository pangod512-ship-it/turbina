//! Limpieza de archivos basura.
use super::elevation::is_elevated;
use super::{CleanReport, CleanupTarget, Result};
use anyhow::anyhow;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHQueryRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHQUERYRBINFO,
};

const ATTR_REPARSE_POINT: u32 = 0x400;
const ATTR_READONLY: u32 = 0x1;

/// Qué archivos de la carpeta raíz se consideran basura.
#[derive(Clone, Copy)]
enum Filter {
    /// Todo el contenido de la carpeta (recursivo).
    All,
    /// Solo archivos directos `thumbcache_*.db`.
    Thumbcache,
}

struct Category {
    id: &'static str,
    label: &'static str,
    description: &'static str,
    requires_admin: bool,
}

const CATEGORIES: &[Category] = &[
    Category { id: "user_temp", label: "Archivos temporales del usuario", description: "Archivos temporales que dejan los programas en tu carpeta Temp.", requires_admin: false },
    Category { id: "windows_temp", label: "Archivos temporales de Windows", description: "Archivos temporales del sistema (C:\\Windows\\Temp).", requires_admin: true },
    Category { id: "wu_cache", label: "Caché de Windows Update", description: "Instaladores de actualizaciones ya descargados que se pueden volver a bajar.", requires_admin: true },
    Category { id: "recycle_bin", label: "Papelera de reciclaje", description: "Archivos que ya borraste y siguen ocupando espacio.", requires_admin: false },
    Category { id: "thumbnails", label: "Miniaturas en caché", description: "Miniaturas de imágenes y vídeos; Windows las regenera solas.", requires_admin: false },
    Category { id: "crash_dumps", label: "Informes de fallos", description: "Volcados de memoria de programas que se cerraron con error.", requires_admin: false },
];

fn category(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

/// Carpeta raíz y filtro de una categoría basada en carpetas.
fn root_of(id: &str) -> Option<(PathBuf, Filter)> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    match id {
        "user_temp" => env("TEMP").or_else(|| env("TMP")).map(|p| (p, Filter::All)),
        "windows_temp" => env("SystemRoot").map(|p| (p.join("Temp"), Filter::All)),
        "wu_cache" => env("SystemRoot").map(|p| (p.join(r"SoftwareDistribution\Download"), Filter::All)),
        "thumbnails" => env("LOCALAPPDATA").map(|p| (p.join(r"Microsoft\Windows\Explorer"), Filter::Thumbcache)),
        "crash_dumps" => env("LOCALAPPDATA").map(|p| (p.join("CrashDumps"), Filter::All)),
        _ => None,
    }
}

/// Valida que la raíz sea una ruta absoluta y profunda (nunca la raíz de un disco ni una carpeta suelta).
fn validate_root(root: &Path) -> Result<()> {
    let comps: Vec<_> = root.components().collect();
    let absolute = matches!(comps.first(), Some(Component::Prefix(_))) && comps.len() >= 4;
    let clean = comps.iter().all(|c| !matches!(c, Component::ParentDir | Component::CurDir));
    if !absolute || !clean {
        return Err(anyhow!("Ruta de limpieza no válida: {}", root.display()));
    }
    let is_link = fs::symlink_metadata(root)
        .map(|m| m.file_attributes() & ATTR_REPARSE_POINT != 0)
        .unwrap_or(false);
    if is_link {
        return Err(anyhow!("La carpeta {} es un enlace y no se limpiará.", root.display()));
    }
    Ok(())
}

/// Antigüedad mínima para considerar un archivo basura (como el Liberador de espacio):
/// evita borrar temporales que un programa abierto está usando ahora mismo.
const MIN_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

fn old_enough(meta: &fs::Metadata) -> bool {
    meta.modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age >= MIN_AGE)
}

/// ¿Este archivo cuenta como basura para el filtro dado?
fn is_junk(filter: Filter, name: &std::ffi::OsStr, meta: &fs::Metadata) -> bool {
    match filter {
        Filter::All => old_enough(meta),
        // Las miniaturas se regeneran solas: no importa su antigüedad.
        Filter::Thumbcache => is_thumbcache(&name.to_string_lossy()),
    }
}

fn is_thumbcache(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("thumbcache_") && n.ends_with(".db")
}

#[derive(Default)]
struct Totals {
    bytes: u64,
    files: u64,
    skipped: u64,
}

/// Mide una carpeta sin seguir enlaces.
fn measure_dir(dir: &Path, filter: Filter, depth_allowed: bool, t: &mut Totals) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
        if meta.file_attributes() & ATTR_REPARSE_POINT != 0 {
            continue;
        }
        if meta.is_dir() {
            if depth_allowed {
                measure_dir(&entry.path(), filter, true, t);
            }
        } else if is_junk(filter, &entry.file_name(), &meta) {
            t.bytes += meta.len();
            t.files += 1;
        }
    }
}

fn remove_file_forced(path: &Path, meta: &fs::Metadata) -> bool {
    if fs::remove_file(path).is_ok() {
        return true;
    }
    if meta.file_attributes() & ATTR_READONLY != 0 {
        let mut perms = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        if fs::set_permissions(path, perms).is_ok() {
            return fs::remove_file(path).is_ok();
        }
    }
    false
}

/// Borra el contenido de `dir` (no `dir`). `root` evita salirse de la carpeta autorizada.
fn clean_dir(root: &Path, dir: &Path, filter: Filter, recursive: bool, t: &mut Totals) {
    if !dir.starts_with(root) {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else {
        t.skipped += 1;
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if !path.starts_with(root) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if meta.file_attributes() & ATTR_REPARSE_POINT != 0 {
            // Un enlace o unión: se quita el enlace en sí, jamás su destino.
            if matches!(filter, Filter::All) && fs::remove_dir(&path).or_else(|_| fs::remove_file(&path)).is_err() {
                t.skipped += 1;
            }
            continue;
        }
        if meta.is_dir() {
            if recursive {
                clean_dir(root, &path, filter, true, t);
                let _ = fs::remove_dir(&path); // solo funciona si quedó vacía
            }
        } else if is_junk(filter, &entry.file_name(), &meta) {
            if remove_file_forced(&path, &meta) {
                t.bytes += meta.len();
                t.files += 1;
            } else {
                t.skipped += 1;
            }
        }
    }
}

fn recycle_bin_info() -> (u64, u64) {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: estructura inicializada con su tamaño; ruta nula = todas las unidades.
    if unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_err() {
        return (0, 0);
    }
    (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64)
}

fn empty_recycle_bin() -> Result<()> {
    // SAFETY: sin ventana propietaria; ruta nula = todas las unidades; sin diálogos ni sonido.
    unsafe {
        SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)
    }
    .map_err(|e| anyhow!("No se pudo vaciar la papelera: {e}"))
}

fn target_for(cat: &'static Category) -> CleanupTarget {
    let (size_bytes, file_count) = if cat.id == "recycle_bin" {
        recycle_bin_info()
    } else if let Some((root, filter)) = root_of(cat.id) {
        let mut t = Totals::default();
        if validate_root(&root).is_ok() {
            measure_dir(&root, filter, !matches!(filter, Filter::Thumbcache), &mut t);
        }
        (t.bytes, t.files)
    } else {
        (0, 0)
    };
    CleanupTarget {
        id: cat.id,
        label: cat.label,
        description: cat.description,
        size_bytes,
        file_count,
        requires_admin: cat.requires_admin,
    }
}

/// Calcula cuánto ocupa cada categoría, sin borrar nada.
/// Puede tardar: llamar desde un hilo aparte.
pub fn scan() -> Result<Vec<CleanupTarget>> {
    Ok(CATEGORIES.iter().map(target_for).collect())
}

/// Borra las categorías indicadas por `id`. Salta archivos en uso.
pub fn clean(ids: &[&str]) -> Result<CleanReport> {
    // Validar todo antes de borrar nada.
    let mut cats = Vec::new();
    let elevated = is_elevated();
    for id in ids {
        let cat = category(id).ok_or_else(|| anyhow!("Categoría de limpieza desconocida: {id}"))?;
        if cat.requires_admin && !elevated {
            return Err(anyhow!("«{}» requiere permisos de administrador.", cat.label));
        }
        if !cats.iter().any(|c: &&Category| c.id == cat.id) {
            cats.push(cat);
        }
    }
    let mut report = CleanReport::default();
    for cat in cats {
        if cat.id == "recycle_bin" {
            let (size, items) = recycle_bin_info();
            if items > 0 {
                empty_recycle_bin()?;
                report.freed_bytes += size;
                report.files_deleted += items;
            }
            continue;
        }
        let Some((root, filter)) = root_of(cat.id) else { continue };
        validate_root(&root)?;
        let mut t = Totals::default();
        clean_dir(&root, &root, filter, !matches!(filter, Filter::Thumbcache), &mut t);
        report.freed_bytes += t.bytes;
        report.files_deleted += t.files;
        report.files_skipped += t.skipped;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbcache_names() {
        assert!(is_thumbcache("thumbcache_256.db"));
        assert!(is_thumbcache("ThumbCache_idx.db"));
        assert!(!is_thumbcache("iconcache_256.db"));
        assert!(!is_thumbcache("thumbcache_256.txt"));
    }

    #[test]
    fn root_validation() {
        assert!(validate_root(Path::new(r"C:\")).is_err());
        assert!(validate_root(Path::new(r"C:\Windows")).is_err());
        assert!(validate_root(Path::new(r"C:\Windows\..\Temp")).is_err());
        assert!(validate_root(Path::new("relativa")).is_err());
        assert!(validate_root(Path::new(r"C:\Windows\Temp")).is_ok());
    }

    #[test]
    fn rejects_unknown_category() {
        assert!(clean(&["../etc"]).is_err());
        assert!(clean(&["desconocida"]).is_err());
    }

    #[test]
    fn clean_dir_removes_only_inside_root() {
        let base = std::env::temp_dir().join(format!("turbina_test_{}", std::process::id()));
        let root = base.join("root");
        let outside = base.join("outside.txt");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.tmp"), b"1234").unwrap();
        fs::write(root.join("sub").join("b.tmp"), b"12").unwrap();
        fs::write(&outside, b"x").unwrap();
        fs::write(root.join("reciente.tmp"), b"999").unwrap();
        let old = std::time::SystemTime::now() - MIN_AGE * 2;
        for p in [root.join("a.tmp"), root.join("sub").join("b.tmp")] {
            fs::File::options().write(true).open(&p).unwrap().set_modified(old).unwrap();
        }
        let mut t = Totals::default();
        clean_dir(&root, &root, Filter::All, true, &mut t);
        assert_eq!((t.files, t.bytes), (2, 6));
        assert!(root.exists() && !root.join("sub").exists());
        assert!(root.join("reciente.tmp").exists(), "no borra archivos recientes");
        assert!(outside.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scan_returns_all_categories() {
        let targets = scan().unwrap();
        let ids: Vec<_> = targets.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["user_temp", "windows_temp", "wu_cache", "recycle_bin", "thumbnails", "crash_dumps"]);
    }
}
