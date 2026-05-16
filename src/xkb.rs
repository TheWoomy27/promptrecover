use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::ptr;

use anyhow::{Context, Result};
use xkbcommon_dl::{
    xkb_context, xkb_context_flags, xkb_key_direction, xkb_keymap, xkb_keymap_compile_flags,
    xkb_rule_names, xkb_state, xkb_state_component,
};

use crate::config::Config;
use crate::input::{KEY_ENTER, KEY_KPENTER, KEY_SPACE, KEY_TAB};

pub struct KeyDecoder {
    xkb: &'static xkbcommon_dl::XkbCommon,
    context: *mut xkb_context,
    keymap: *mut xkb_keymap,
    state: *mut xkb_state,
    counts: HashMap<u16, u32>,
}

impl KeyDecoder {
    pub fn new(config: &Config) -> Result<Self> {
        let xkb = xkbcommon_dl::xkbcommon_option().context("libxkbcommon.so is not available")?;

        let context = unsafe { (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS) };
        if context.is_null() {
            anyhow::bail!("xkb_context_new returned null");
        }

        let model = cstring_opt(&config.keyboard_model)?;
        let layout = cstring_opt(&config.keyboard_layout)?;
        let variant = cstring_opt(&config.keyboard_variant)?;
        let options = cstring_opt(&config.keyboard_options)?;

        let names = xkb_rule_names {
            rules: ptr::null(),
            model: opt_ptr(&model),
            layout: opt_ptr(&layout),
            variant: opt_ptr(&variant),
            options: opt_ptr(&options),
        };

        let keymap = unsafe {
            (xkb.xkb_keymap_new_from_names)(
                context,
                &names,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        if keymap.is_null() {
            unsafe {
                (xkb.xkb_context_unref)(context);
            }
            anyhow::bail!("xkb_keymap_new_from_names returned null");
        }

        let state = unsafe { (xkb.xkb_state_new)(keymap) };
        if state.is_null() {
            unsafe {
                (xkb.xkb_keymap_unref)(keymap);
                (xkb.xkb_context_unref)(context);
            }
            anyhow::bail!("xkb_state_new returned null");
        }

        Ok(Self {
            xkb,
            context,
            keymap,
            state,
            counts: HashMap::new(),
        })
    }

    pub fn process(&mut self, code: u16, value: i32) -> Option<String> {
        match value {
            1 => self.press(code),
            2 => {}
            0 => {
                self.release(code);
                return None;
            }
            _ => return None,
        }

        if value == 1 || value == 2 {
            return self.text_for_code(code);
        }

        None
    }

    fn press(&mut self, code: u16) {
        let count = self.counts.entry(code).or_insert(0);
        if *count == 0 {
            unsafe {
                (self.xkb.xkb_state_update_key)(
                    self.state,
                    evdev_to_xkb(code),
                    xkb_key_direction::XKB_KEY_DOWN,
                );
            }
        }
        *count += 1;
    }

    fn release(&mut self, code: u16) {
        let Some(count) = self.counts.get_mut(&code) else {
            return;
        };
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.counts.remove(&code);
            unsafe {
                (self.xkb.xkb_state_update_key)(
                    self.state,
                    evdev_to_xkb(code),
                    xkb_key_direction::XKB_KEY_UP,
                );
            }
        }
    }

    fn text_for_code(&self, code: u16) -> Option<String> {
        let mut buf = [0 as libc::c_char; 128];
        let written = unsafe {
            (self.xkb.xkb_state_key_get_utf8)(
                self.state,
                evdev_to_xkb(code),
                buf.as_mut_ptr(),
                buf.len(),
            )
        };

        let mut text = if written > 0 {
            unsafe { CStr::from_ptr(buf.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        } else {
            match code {
                KEY_ENTER | KEY_KPENTER => "\n".to_string(),
                KEY_TAB => "\t".to_string(),
                KEY_SPACE => " ".to_string(),
                _ => return None,
            }
        };

        if text == "\r" {
            text = "\n".to_string();
        }

        if text
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
        {
            return None;
        }

        Some(text)
    }

    #[allow(dead_code)]
    pub fn mod_active(&self, name: &[u8]) -> bool {
        unsafe {
            (self.xkb.xkb_state_mod_name_is_active)(
                self.state,
                name.as_ptr() as *const libc::c_char,
                xkb_state_component::XKB_STATE_MODS_EFFECTIVE,
            ) != 0
        }
    }
}

impl Drop for KeyDecoder {
    fn drop(&mut self) {
        unsafe {
            if !self.state.is_null() {
                (self.xkb.xkb_state_unref)(self.state);
            }
            if !self.keymap.is_null() {
                (self.xkb.xkb_keymap_unref)(self.keymap);
            }
            if !self.context.is_null() {
                (self.xkb.xkb_context_unref)(self.context);
            }
        }
    }
}

fn evdev_to_xkb(code: u16) -> u32 {
    code as u32 + 8
}

fn cstring_opt(value: &Option<String>) -> Result<Option<CString>> {
    value
        .as_ref()
        .map(|value| CString::new(value.as_str()).context("XKB option contains a NUL byte"))
        .transpose()
}

fn opt_ptr(value: &Option<CString>) -> *const libc::c_char {
    value
        .as_ref()
        .map(|value| value.as_ptr())
        .unwrap_or(ptr::null())
}
