# Turbina

Optimizador ligero de Windows hecho en Rust. Hace lo útil de un "PC Manager"
sin quedarse gastando memoria en segundo plano: un solo `.exe` de ~7 MB, sin
servicios ni procesos auxiliares.

| | |
|---|---|
| RAM con la ventana abierta | ~30–80 MB (depende del driver gráfico) |
| RAM minimizada | ~1 MB activa |
| CPU en reposo | ~0 % |

## Qué hace

- **Inicio**: RAM, CPU (uso y GHz reales con turbo), **temperaturas de CPU y GPU**,
  discos, tiempo encendido y gráfico de los últimos 60 s. Botón **Impulsar**
  para liberar RAM.
- **Procesos**: lista ordenable con filtro; cierra procesos (protege los críticos
  de Windows y pide confirmación).
- **Inicio de Windows**: activa/desactiva programas de arranque igual que el
  Administrador de tareas (no borra nada, se puede revertir).
- **Limpieza**: temporales, caché de Windows Update, papelera, miniaturas e
  informes de fallos. Muestra cuánto libera antes de borrar y nunca toca
  archivos de menos de 24 h.
- **Servicios**: lista cerrada de servicios seguros de desactivar (telemetría,
  etc.) con botón para restaurar el valor de fábrica. No expone Defender,
  Windows Update ni el firewall.
- **Equipo**: detecta solo los componentes del equipo donde se ejecuta
  (fabricante, modelo, placa, CPU, RAM, GPU con VRAM, discos SSD/HDD, batería) y
  permite activar el **inicio con Windows**.

### Inicio con Windows

Se registra como tarea programada "al iniciar sesión" con el nivel más alto, así
Turbina se abre **minimizada y ya como administrador, sin el aviso de UAC**. La
tarea no se detiene con batería ni tiene límite de tiempo. Minimizada no mide
nada ni se redibuja, y devuelve su memoria a Windows.

### Temperaturas

- **CPU**: zonas térmicas ACPI de Windows (la más caliente). Algunos equipos no
  las exponen y se muestra "—".
- **GPU**: la misma fuente que el Administrador de tareas (D3DKMT), válida para
  NVIDIA, AMD e Intel dedicadas. Las integradas no suelen publicarla y una GPU
  dedicada en reposo (portátiles) puede no dar dato.

## Instalar en otro equipo

1. Descarga `turbina.exe` e `install.ps1` de la página **Releases**.
2. Ponlos en la misma carpeta, clic derecho en `install.ps1` >
   **Ejecutar con PowerShell** y acepta el aviso de administrador.

Queda en `C:\Program Files\Turbina`, con acceso en el menú Inicio, y se abre
minimizada en cada inicio de sesión. Para desinstalar:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Uninstall
```

También se puede usar sin instalar: doble clic en `turbina.exe`.

Opciones de línea de comandos:

| Opción | Qué hace |
|---|---|
| `--minimized` | Abre minimizada |
| `--autostart-on` | Activa el inicio con Windows y sale |
| `--autostart-off` | Lo quita y sale |

## Compilar

Requisitos: [Rust](https://rustup.rs) (stable, MSVC) y Visual Studio Build
Tools con C++.

```powershell
cargo build --release
```

El ejecutable queda en `target\release\turbina.exe`. `cargo test` ejecuta las
pruebas (no modifican el sistema).

Estructura:

- `src/sys/`: todo lo que habla con Windows (monitor, temperaturas, hardware,
  memoria, inicio, limpieza, servicios, elevación).
- `src/ui/`: interfaz con [egui](https://github.com/emilk/egui).
- `build.rs`: incrusta el manifiesto que pide administrador.

## Publicar una versión

```powershell
git tag v0.2.0
git push origin v0.2.0
```

GitHub Actions compila y adjunta `turbina.exe` e `install.ps1` a la Release.

## Licencia

MIT
