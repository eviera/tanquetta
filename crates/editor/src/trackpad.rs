//! Tres dedos sobre el pad de la Mac: hacia arriba acerca el mapa y hacia abajo lo aleja.
//!
//! winit no avisa de los dedos, solo del desplazamiento y del pellizco, así que se los pide a macOS directamente. Llegan aunque esté
//! activado «arrastrar con tres dedos», que además manda un arrastre de mouse: `canvas::swipe` se ocupa de que no se pisen.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

/// Pasado este tiempo sin novedades, los dedos no se están moviendo o ya no están.
const FRESH: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Fingers {
    /// Altura media de los tres dedos, de 0 (abajo) a 1 (arriba), y cuándo se supo.
    last: Option<(f32, Instant)>,
    /// Lo que subieron desde la última consulta, en altos del pad.
    climb: f32,
}

#[derive(Clone, Default)]
pub struct Trackpad(Rc<RefCell<Fingers>>);

impl Trackpad {
    /// Dónde está cada dedo apoyado. Solo cuentan si son tres: con cuatro, los gestos son del sistema.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "por ahora solo se leen los dedos en la Mac"))]
    pub fn touch(&self, heights: &[f32]) {
        let mut fingers = self.0.borrow_mut();
        if heights.len() != 3 {
            fingers.last = None;
            return;
        }
        let height = heights.iter().sum::<f32>() / 3.0;
        if let Some((before, _)) = fingers.last {
            fingers.climb += height - before;
        }
        fingers.last = Some((height, Instant::now()));
    }

    /// Si hay tres dedos moviéndose.
    pub fn three(&self) -> bool {
        self.0.borrow().last.is_some_and(|(_, at)| at.elapsed() < FRESH)
    }

    /// Si los tres dedos siguen apoyados, aunque estén quietos.
    pub fn resting(&self) -> bool {
        self.0.borrow().last.is_some()
    }

    /// Lo que subieron los dedos desde la última vez que se preguntó.
    pub fn take(&self) -> f32 {
        std::mem::take(&mut self.0.borrow_mut().climb)
    }

    /// Empieza a escuchar el pad en la ventana del editor.
    #[cfg(target_os = "macos")]
    pub fn listen(&self, creation: &eframe::CreationContext) {
        use block2::RcBlock;
        use objc2_app_kit::{NSEvent, NSEventMask, NSTouchPhase, NSTouchType, NSTouchTypeMask, NSView};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let Ok(RawWindowHandle::AppKit(window)) = creation.window_handle().map(|handle| handle.as_raw()) else { return };
        // SAFETY: es la vista de la ventana recién creada, y estamos en el hilo principal.
        let view: &NSView = unsafe { window.ns_view.cast().as_ref() };
        view.setAllowedTouchTypes(NSTouchTypeMask::Indirect);

        let (pad, ctx) = (self.clone(), creation.egui_ctx.clone());
        let handler = RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
            // SAFETY: macOS entrega un evento válido mientras dura la llamada.
            let touches = unsafe { event.as_ref() }.allTouches();
            // A veces llega un aviso sin ningún dedo en medio de un gesto: no quiere decir que se levantaron.
            if touches.count() > 0 {
                let down = touches.iter().filter(|touch| {
                    touch.r#type() == NSTouchType::Indirect
                        && !touch.isResting()
                        && NSTouchPhase::Touching.contains(touch.phase())
                });
                let before = pad.resting();
                pad.touch(&down.map(|touch| touch.normalizedPosition().y as f32).collect::<Vec<_>>());
                // También al levantarlos, para soltar la flecha.
                if before || pad.resting() {
                    ctx.request_repaint();
                }
            }
            event.as_ptr()
        });
        // SAFETY: el bloque devuelve el mismo evento que recibió.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::Gesture, &handler) };
        // Escucha mientras el programa esté abierto.
        std::mem::forget(monitor);
    }
}
