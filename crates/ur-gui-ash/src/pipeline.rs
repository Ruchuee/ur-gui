use std::mem::{offset_of, size_of};

use ash::prelude::VkResult;
use ash::vk;
use ur_gui::draw::{Vertex, shader};

/// What a [`Renderer`](crate::Renderer) draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderTarget {
    /// Dynamic rendering (`vkCmdBeginRendering`) with one color attachment. The device must
    /// have the feature `dynamicRendering`.
    Dynamic {
        /// Must not be an sRGB format.
        color_format: vk::Format,
        /// `UNDEFINED` if there is no such attachment. It is neither read nor written.
        depth_format: vk::Format,
        /// `UNDEFINED` if there is no such attachment. It is neither read nor written.
        stencil_format: vk::Format,
    },
    /// A subpass with one color attachment, whose format must not be an sRGB one. Compatible
    /// render passes work too.
    RenderPass {
        render_pass: vk::RenderPass,
        subpass: u32,
    },
}

impl RenderTarget {
    /// Dynamic rendering without a depth or stencil attachment.
    pub fn dynamic(color_format: vk::Format) -> Self {
        Self::Dynamic {
            color_format,
            depth_format: vk::Format::UNDEFINED,
            stencil_format: vk::Format::UNDEFINED,
        }
    }

    /// The renderer cannot know this about a render pass.
    pub(crate) fn is_known_to_be_srgb(&self) -> bool {
        let Self::Dynamic { color_format, .. } = self else {
            return false;
        };
        matches!(
            *color_format,
            vk::Format::R8_SRGB
                | vk::Format::R8G8_SRGB
                | vk::Format::R8G8B8_SRGB
                | vk::Format::B8G8R8_SRGB
                | vk::Format::R8G8B8A8_SRGB
                | vk::Format::B8G8R8A8_SRGB
                | vk::Format::A8B8G8R8_SRGB_PACK32
        )
    }
}

pub unsafe fn create_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    target: RenderTarget,
    samples: vk::SampleCountFlags,
    dual_source_blending: bool,
) -> VkResult<vk::Pipeline> {
    let (code, color_mask, alpha_mask) = if dual_source_blending {
        (
            shader::SPIRV_DUAL_SOURCE,
            vk::BlendFactor::ONE_MINUS_SRC1_COLOR,
            vk::BlendFactor::ONE_MINUS_SRC1_ALPHA,
        )
    } else {
        (
            shader::SPIRV_SINGLE_SOURCE,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        )
    };

    let vertex_bindings = [vk::VertexInputBindingDescription {
        binding: 0,
        stride: size_of::<Vertex>() as u32,
        input_rate: vk::VertexInputRate::VERTEX,
    }];
    let attribute = |location, format, offset| vk::VertexInputAttributeDescription {
        location,
        binding: 0,
        format,
        offset: offset as u32,
    };
    let vertex_attributes = [
        attribute(0, vk::Format::R32G32_SFLOAT, offset_of!(Vertex, pos)),
        attribute(1, vk::Format::R32G32_SFLOAT, offset_of!(Vertex, uv)),
        attribute(2, vk::Format::R8G8B8A8_UNORM, offset_of!(Vertex, color)),
    ];
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&vertex_bindings)
        .vertex_attribute_descriptions(&vertex_attributes);
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        // Both sides of triangles are drawn.
        .cull_mode(vk::CullModeFlags::NONE)
        .line_width(1.0);
    let multisample =
        vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(samples);
    let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default();
    let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(color_mask)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(alpha_mask)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
    let dynamic = vk::PipelineDynamicStateCreateInfo::default()
        .dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);

    let module_info = vk::ShaderModuleCreateInfo::default().code(code);
    // SAFETY: the SPIR-V is valid and the application vouches for the rest.
    let module = unsafe { device.create_shader_module(&module_info, None)? };
    let stage = |stage, name| {
        vk::PipelineShaderStageCreateInfo::default()
            .stage(stage)
            .module(module)
            .name(name)
    };
    let stages = [
        stage(vk::ShaderStageFlags::VERTEX, c"vertex_main"),
        stage(vk::ShaderStageFlags::FRAGMENT, c"fragment_main"),
    ];
    let mut info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&rasterization)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth_stencil)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(layout);

    let color_formats;
    let mut rendering;
    match target {
        RenderTarget::Dynamic {
            color_format,
            depth_format,
            stencil_format,
        } => {
            color_formats = [color_format];
            rendering = vk::PipelineRenderingCreateInfo::default()
                .color_attachment_formats(&color_formats)
                .depth_attachment_format(depth_format)
                .stencil_attachment_format(stencil_format);
            info = info.push_next(&mut rendering);
        }
        RenderTarget::RenderPass {
            render_pass,
            subpass,
        } => info = info.render_pass(render_pass).subpass(subpass),
    }
    // SAFETY: as above.
    unsafe {
        let result = device.create_graphics_pipelines(cache, &[info], None);
        device.destroy_shader_module(module, None);
        match result {
            Ok(pipelines) => Ok(pipelines[0]),
            Err((_, error)) => Err(error),
        }
    }
}
