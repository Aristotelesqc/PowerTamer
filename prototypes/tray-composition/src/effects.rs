//! Minimal Direct2D effect descriptions for `CompositionEffectFactory`, standing in for Win2D.
//!
//! The acrylic recipe needs two effects: `Flood` (a solid color) and `Blend` (W3C blend modes).
//! Composition reads them through `IGraphicsEffectD2D1Interop`.
use std::sync::Mutex;
use windows::Foundation::PropertyValue;
use windows::Graphics::Effects::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1Blend, CLSID_D2D1Flood};
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    props: Vec<IInspectable>,
    sources: Vec<IGraphicsEffectSource>,
    name: Mutex<HSTRING>,
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().unwrap().clone())
    }
    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.lock().unwrap() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        // No animatable properties.
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.props.len() as u32)
    }
    fn GetProperty(&self, index: u32) -> Result<windows::Foundation::IPropertyValue> {
        self.props
            .get(index as usize)
            .ok_or_else(|| Error::from(E_INVALIDARG))?
            .cast()
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.sources
            .get(index as usize)
            .cloned()
            .ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

fn effect(
    id: GUID,
    props: Vec<IInspectable>,
    sources: Vec<IGraphicsEffectSource>,
) -> IGraphicsEffect {
    Effect {
        id,
        props,
        sources,
        name: Mutex::new(HSTRING::new()),
    }
    .into()
}

/// A solid color, straight alpha, components in 0..=1.
pub fn flood(rgba: [f32; 4]) -> Result<IGraphicsEffectSource> {
    effect(
        CLSID_D2D1Flood,
        vec![PropertyValue::CreateSingleArray(&rgba)?],
        vec![],
    )
    .cast()
}

/// `foreground` blended over `background` with a `D2D1_BLEND_MODE`.
pub fn blend(
    mode: i32,
    background: IGraphicsEffectSource,
    foreground: IGraphicsEffectSource,
) -> Result<IGraphicsEffect> {
    Ok(effect(
        CLSID_D2D1Blend,
        vec![PropertyValue::CreateUInt32(mode as u32)?],
        // Blend input 0 is the foreground (Win2D `BlendEffect.Foreground`), input 1 the
        // background: measured, the other order inverts the recipe.
        vec![foreground, background],
    ))
}
