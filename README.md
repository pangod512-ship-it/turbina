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

### Actualizaciones

Turbina busca versiones nuevas en las Releases de este repositorio 1 minuto
después de arrancar y luego cada 12 horas. Si hay una, avisa arriba de la
ventana con un botón **Actualizar ahora**. Con "Instalar actualizaciones
automáticamente" activado (pestaña Equipo, por defecto sí), la instala sola
en cuanto la ventana está minimizada y se vuelve a abrir minimizada.

La descarga se verifica con el SHA-256 que publica GitHub antes de reemplazar
nada. La búsqueda usa el cliente HTTPS de Windows (sin librerías extra) y
sube la RAM unos 3 segundos; después la app vuelve a ~1 MB.

## Instalar en otro equipo

1. Descarga `turbina.exe` de la página **Releases**.
2. Ábrelo (acepta el aviso de administrador) y pulsa **Instalar** en el aviso
   de arriba.

Queda en `C:\Program Files\Turbina`, con accesos en el menú Inicio y el
escritorio, aparece en **Configuración > Aplicaciones instaladas** y se abre
minimizada en cada inicio de sesión. Si ya está abierta, abrirla otra vez trae
la ventana al frente en lugar de abrir una segunda copia.

Para desinstalar: pestaña **Equipo > Desinstalar Turbina**, o desde
**Aplicaciones instaladas** de Windows.

Windows SmartScreen puede avisar la primera vez porque el `.exe` no está
firmado: **Más información > Ejecutar de todas formas**.

Opciones de línea de comandos:

| Opción | Qué hace |
|---|---|
| `--minimized` | Abre minimizada |
| `--install` | Instala sin ventana (código de salida 0 = bien) |
| `--uninstall` | Desinstala preguntando; con `--silent`, sin preguntar |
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
  memoria, inicio, limpieza, servicios, elevación, instalación,
  actualizaciones).
- `src/ui/`: interfaz con [egui](https://github.com/emilk/egui).
- `build.rs`: incrusta el manifiesto que pide administrador.

## Publicar una versión

1. Sube el número en `Cargo.toml` (`version = "0.3.0"`) y haz commit.
2. Crea y sube la etiqueta con el mismo número:

```powershell
git tag v0.3.0
git push origin main v0.3.0
```

GitHub Actions compila y adjunta `turbina.exe` a la Release. Las copias
instaladas la detectan solas. El número de `Cargo.toml` debe subir: es el que
cada copia compara con la Release para saber si hay una nueva.

## Licencia

MIT
