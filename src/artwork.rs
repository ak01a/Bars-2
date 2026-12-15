use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties as Properties;

pub const SIZE: usize = 56;

pub fn decode(media: &Properties) -> Option<Vec<u8>> {
    let stream = media.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(SIZE as u32).ok()?;
    transform.SetScaledHeight(SIZE as u32).ok()?;
    let pixels = decoder.GetPixelDataTransformedAsync(
        BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &transform,
        ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage,
    ).ok()?.get().ok()?.DetachPixelData().ok()?;
    (pixels.len() == SIZE * SIZE * 4).then(|| pixels.to_vec())
}

#[repr(C)]
struct BitmapHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    reserved: [u32;6],
}

#[link(name="gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(dc:isize, info:*const BitmapHeader, usage:u32,
        pixels:*mut *mut u8, section:isize, offset:u32)->isize;
}

pub fn bitmap(data:&[u8])->isize {
    if data.len()!=SIZE*SIZE*4{return 0;}
    let info=BitmapHeader {
        size:40,width:SIZE as i32,height:-(SIZE as i32),planes:1,bits:32,reserved:[0;6]
    };
    let mut pixels=std::ptr::null_mut();
    unsafe {
        let handle=CreateDIBSection(0,&info,0,&mut pixels,0,0);
        if handle!=0 {std::ptr::copy_nonoverlapping(data.as_ptr(),pixels,data.len());}
        handle
    }
}

#[test]
fn checks_bitmap_size_and_creates_surface() {
    assert_eq!(bitmap(&[0]),0);
    let handle=bitmap(&vec![128;SIZE*SIZE*4]);
    assert_ne!(handle,0);
    unsafe{super::DeleteObject(handle);}
}
