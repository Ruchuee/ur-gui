//! Memory, buffers and images.

use std::ptr::NonNull;

use ash::prelude::VkResult;
use ash::vk;

/// The device and what is needed to allocate from it.
pub struct Gpu {
    pub device: ash::Device,
    pub memory: vk::PhysicalDeviceMemoryProperties,
}

impl Gpu {
    /// Allocates from a type of memory that has all the `required` properties, and the
    /// `preferred` ones as long as such memory is left.
    unsafe fn allocate(
        &self,
        requirements: vk::MemoryRequirements,
        required: vk::MemoryPropertyFlags,
        preferred: vk::MemoryPropertyFlags,
    ) -> VkResult<vk::DeviceMemory> {
        // Of no use here, or only allowed with a device feature.
        let unusable = !(vk::MemoryPropertyFlags::DEVICE_LOCAL
            | vk::MemoryPropertyFlags::HOST_VISIBLE
            | vk::MemoryPropertyFlags::HOST_COHERENT
            | vk::MemoryPropertyFlags::HOST_CACHED);
        let types = self.memory.memory_types_as_slice();
        let candidates = |with_preferred: bool| {
            (0u32..).zip(types).filter(move |&(index, ty)| {
                let flags = ty.property_flags;
                requirements.memory_type_bits & (1 << index) != 0
                    && flags.contains(required)
                    && !flags.intersects(unusable)
                    && flags.contains(preferred) == with_preferred
            })
        };
        let mut result = Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY);
        for (index, _) in candidates(true).chain(candidates(false)) {
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(index);
            result = unsafe { self.device.allocate_memory(&info, None) };
            if result.is_ok() {
                break;
            }
        }
        result
    }
}

/// A buffer in memory that stays mapped.
pub struct Buffer {
    pub buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: NonNull<u8>,
    size: usize,
}

// SAFETY: `mapped` points to memory that belongs to the buffer, and is only written to through
// `&mut`.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}

impl Buffer {
    unsafe fn new(
        gpu: &Gpu,
        size: usize,
        usage: vk::BufferUsageFlags,
        preferred: vk::MemoryPropertyFlags,
    ) -> VkResult<Self> {
        let device = &gpu.device;
        unsafe {
            let info = vk::BufferCreateInfo::default()
                .size(size as u64)
                .usage(usage);
            let buffer = device.create_buffer(&info, None)?;
            let mut memory = vk::DeviceMemory::null();
            let mapped = (|| {
                memory = gpu.allocate(
                    device.get_buffer_memory_requirements(buffer),
                    // There always is memory with both.
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                    preferred,
                )?;
                device.bind_buffer_memory(buffer, memory, 0)?;
                device.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
            })();
            let mapped = mapped.and_then(|pointer| {
                NonNull::new(pointer.cast()).ok_or(vk::Result::ERROR_MEMORY_MAP_FAILED)
            });
            match mapped {
                Ok(mapped) => Ok(Self {
                    buffer,
                    memory,
                    mapped,
                    size,
                }),
                Err(error) => {
                    device.destroy_buffer(buffer, None);
                    device.free_memory(memory, None);
                    Err(error)
                }
            }
        }
    }

    fn write(&mut self, offset: usize, bytes: &[u8]) {
        assert!(offset <= self.size && bytes.len() <= self.size - offset);
        // SAFETY: the range is within the mapped memory, which nothing in Rust refers to. It
        // may be uncached, so it is written to in one go and never read.
        unsafe {
            let target = self.mapped.as_ptr().add(offset);
            target.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        }
    }

    pub unsafe fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_buffer(self.buffer, None);
            device.free_memory(self.memory, None);
        }
    }
}

/// Where something was written to.
#[derive(Clone, Copy)]
pub struct Location {
    pub buffer: vk::Buffer,
    pub offset: u64,
}

/// Collects the data of one frame in a buffer, which is replaced by a larger one when it gets
/// too small.
pub struct Arena {
    usage: vk::BufferUsageFlags,
    preferred: vk::MemoryPropertyFlags,
    buffer: Option<Buffer>,
    used: usize,
}

impl Arena {
    const MIN_SIZE: usize = 1 << 16;
    /// Enough for every kind of data, including texels.
    const ALIGNMENT: usize = 16;

    pub fn new(usage: vk::BufferUsageFlags, preferred: vk::MemoryPropertyFlags) -> Self {
        Self {
            usage,
            preferred,
            buffer: None,
            used: 0,
        }
    }

    /// Starts over. The GPU must be done with everything written so far.
    pub fn reset(&mut self) {
        self.used = 0;
    }

    /// Takes the buffer if it is larger than what is worth keeping.
    pub fn take_if_larger(&mut self, size: usize) -> Option<Buffer> {
        self.buffer.take_if(|buffer| buffer.size > size)
    }

    pub fn take(&mut self) -> Option<Buffer> {
        self.buffer.take()
    }

    /// Writes the parts one after another. If that takes a new buffer, the old one goes to
    /// `replaced` and has to be kept until the GPU is done with it.
    pub unsafe fn write<'a>(
        &mut self,
        gpu: &Gpu,
        parts: impl Iterator<Item = &'a [u8]> + Clone,
        replaced: impl FnOnce(Buffer),
    ) -> VkResult<Location> {
        let len: usize = parts.clone().map(<[u8]>::len).sum();
        let mut start = self.used.next_multiple_of(Self::ALIGNMENT);
        let size = self.buffer.as_ref().map_or(0, |buffer| buffer.size);
        if self.buffer.is_none() || start + len > size {
            // With room to spare, or an animation would replace it every frame.
            let size = (len + len / 2).max(size * 2).max(Self::MIN_SIZE);
            let buffer = unsafe { Buffer::new(gpu, size, self.usage, self.preferred)? };
            if let Some(old) = self.buffer.replace(buffer) {
                replaced(old);
            }
            start = 0;
        }
        let buffer = self.buffer.as_mut().expect("it was just created");
        self.used = start;
        for part in parts {
            buffer.write(self.used, part);
            self.used += part.len();
        }
        Ok(Location {
            buffer: buffer.buffer,
            offset: start as u64,
        })
    }
}

/// A sampled 2D image.
pub struct Image {
    pub image: vk::Image,
    pub view: vk::ImageView,
    memory: vk::DeviceMemory,
}

impl Image {
    pub const RANGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    };

    pub unsafe fn new(gpu: &Gpu, [width, height]: [u32; 2], format: vk::Format) -> VkResult<Self> {
        let device = &gpu.device;
        unsafe {
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(format)
                .extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
                .initial_layout(vk::ImageLayout::UNDEFINED);
            let mut this = Self {
                image: device.create_image(&info, None)?,
                view: vk::ImageView::null(),
                memory: vk::DeviceMemory::null(),
            };
            let result = (|| {
                this.memory = gpu.allocate(
                    device.get_image_memory_requirements(this.image),
                    vk::MemoryPropertyFlags::empty(),
                    vk::MemoryPropertyFlags::DEVICE_LOCAL,
                )?;
                device.bind_image_memory(this.image, this.memory, 0)?;
                let info = vk::ImageViewCreateInfo::default()
                    .image(this.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(Self::RANGE);
                this.view = device.create_image_view(&info, None)?;
                Ok(())
            })();
            if let Err(error) = result {
                this.destroy(device);
                return Err(error);
            }
            Ok(this)
        }
    }

    pub unsafe fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}
