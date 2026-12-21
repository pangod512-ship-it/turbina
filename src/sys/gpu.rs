//! Temperatura de las GPU por D3DKMT (la misma fuente que usa el Administrador
//! de tareas). Funciona con cualquier fabricante cuyo driver WDDM 2.4+ la
//! publique; si no, la temperatura queda en `None`. No requiere administrador.

use windows::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERINFO,
    D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
    D3DKMT_QUERYADAPTERINFO, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERREGISTRYINFO,
    KMTQUERYADAPTERINFOTYPE,
};

struct Adapter {
    handle: u32,
    name: String,
}

/// Adaptadores abiertos una vez; se cierran en `Drop`.
pub(crate) struct GpuSensors {
    adapters: Vec<Adapter>,
}

// SAFETY: los handles D3DKMT son enteros válidos en cualquier hilo del proceso.
unsafe impl Send for GpuSensors {}

fn query<T: Default>(handle: u32, kind: KMTQUERYADAPTERINFOTYPE, mut value: T) -> Option<T> {
    let mut q = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle,
        Type: kind,
        pPrivateDriverData: &mut value as *mut T as *mut core::ffi::c_void,
        PrivateDriverDataSize: std::mem::size_of::<T>() as u32,
    };
    // SAFETY: `q` apunta a `value`, del tamaño declarado, vivo durante la llamada.
    let status = unsafe { D3DKMTQueryAdapterInfo(&mut q) };
    status.is_ok().then_some(value)
}

fn wide_to_string(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end]).trim().to_string()
}

impl GpuSensors {
    pub(crate) fn new() -> Self {
        let mut list = D3DKMT_ENUMADAPTERS2::default();
        // SAFETY: primera llamada con puntero nulo: solo devuelve el número de adaptadores.
        if unsafe { D3DKMTEnumAdapters2(&mut list) }.is_err() || list.NumAdapters == 0 {
            return Self { adapters: Vec::new() };
        }
        let mut infos = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
        list.pAdapters = infos.as_mut_ptr();
        // SAFETY: el buffer tiene `NumAdapters` elementos.
        if unsafe { D3DKMTEnumAdapters2(&mut list) }.is_err() {
            return Self { adapters: Vec::new() };
        }
        infos.truncate(list.NumAdapters as usize);

        let mut adapters = Vec::new();
        for info in infos {
            let name = query(info.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO, D3DKMT_ADAPTERREGISTRYINFO::default())
                .map(|r| wide_to_string(&r.AdapterString))
                .unwrap_or_default();
            // El renderizador por software de Microsoft no es una GPU real.
            if name.is_empty() || name.contains("Microsoft Basic Render") {
                close(info.hAdapter);
                continue;
            }
            adapters.push(Adapter { handle: info.hAdapter, name });
        }
        Self { adapters }
    }

    /// (nombre, temperatura °C) de cada GPU. `None` si el driver no la publica
    /// o la GPU está apagada (p. ej. la dedicada de un portátil en reposo).
    pub(crate) fn temperatures(&self) -> Vec<(String, Option<f32>)> {
        self.adapters
            .iter()
            .map(|a| {
                let perf = query(
                    a.handle,
                    KMTQAITYPE_ADAPTERPERFDATA,
                    D3DKMT_ADAPTER_PERFDATA { PhysicalAdapterIndex: 0, ..Default::default() },
                );
                // Viene en décimas de grado Celsius; 0 = sin dato.
                let temp = perf
                    .map(|p| p.Temperature as f32 / 10.0)
                    .filter(|t| *t > 1.0 && *t < 150.0);
                (a.name.clone(), temp)
            })
            .collect()
    }
}

fn close(handle: u32) {
    let c = D3DKMT_CLOSEADAPTER { hAdapter: handle };
    // SAFETY: handle obtenido de D3DKMTEnumAdapters2 y cerrado una sola vez.
    let _ = unsafe { D3DKMTCloseAdapter(&c) };
}

impl Drop for GpuSensors {
    fn drop(&mut self) {
        for a in &self.adapters {
            close(a.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_without_failing() {
        let s = GpuSensors::new();
        for (name, t) in s.temperatures() {
            println!("GPU {name}: {t:?}");
            assert!(!name.is_empty());
        }
    }
}
