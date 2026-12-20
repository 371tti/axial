use std::{
    io::{Cursor, Write},
    mem::{offset_of, size_of},
    path::Path,
    process::Command,
};

use ash::{vk, vk::Handle};
use rspirv::{
    dr::{Module, Operand},
    spirv::{BuiltIn, Decoration as D, ExecutionMode, ExecutionModel, Op, StorageClass},
};

use super::{COLOR_FORMAT, Pipeline, PushConstants, Renderer, Result, ShaderSource};

impl ShaderSource {
    /// Progress comes from the draw item, so decorations need no wall clock.
    pub fn decoration(path: &Path) -> Result<Self> {
        let mut source = tempfile::Builder::new().suffix(".slang").tempfile()?;
        source.write_all(include_bytes!("shader.slang"))?;
        let output = Command::new("slangc")
            .args([
                "-target",
                "spirv",
                "-fvk-use-entrypoint-name",
                "-stage",
                "fragment",
                "-entry",
                "fragmentMain",
                "-DAXIAL_DECORATION",
                "--",
            ])
            .arg(source.path())
            .arg(path)
            .output()
            .map_err(|e| format!("slangc: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "slangc {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        // --check-config also runs without a Vulkan device.
        shader_words(&output.stdout, ExecutionModel::Fragment)?;
        Ok(Self {
            vertex_spirv: None,
            fragment_spirv: output.stdout.into(),
            uses_time: false,
        })
    }
}

impl Renderer {
    pub(super) fn create_pipeline(
        &mut self,
        vertex_bytes: &[u8],
        fragment_bytes: &[u8],
        bounded: bool,
        uses_time: bool,
    ) -> Result<Pipeline> {
        let device = &self.vulkan.device;
        let vertex_words = shader_words(vertex_bytes, ExecutionModel::Vertex)?;
        let fragment_words = shader_words(fragment_bytes, ExecutionModel::Fragment)?;
        let vertex_info = vk::ShaderModuleCreateInfo::default().code(&vertex_words);
        let vertex = unsafe { device.create_shader_module(&vertex_info, None)? };
        let fragment = match unsafe {
            device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&fragment_words),
                None,
            )
        } {
            Ok(module) => module,
            Err(error) => {
                unsafe { device.destroy_shader_module(vertex, None) };
                return Err(error.into());
            }
        };

        let result = self.create_graphics_pipeline(vertex, fragment);
        unsafe {
            self.vulkan.device.destroy_shader_module(vertex, None);
            self.vulkan.device.destroy_shader_module(fragment, None);
        }
        Ok(Pipeline {
            handle: result?,
            bounded,
            uses_time,
        })
    }

    fn create_graphics_pipeline(
        &mut self,
        vertex: vk::ShaderModule,
        fragment: vk::ShaderModule,
    ) -> Result<vk::Pipeline> {
        let device = &self.vulkan.device;
        let push_range = vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushConstants>() as u32);
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(std::slice::from_ref(&self.descriptor_set_layout))
            .push_constant_ranges(std::slice::from_ref(&push_range));
        if self.pipeline_layout.is_null() {
            self.pipeline_layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };
        }

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vertex)
                .name(c"vertexMain"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fragment)
                .name(c"fragmentMain"),
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let blend = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let blend_state = vk::PipelineColorBlendStateCreateInfo::default()
            .attachments(std::slice::from_ref(&blend));
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let formats = [COLOR_FORMAT];
        let mut rendering =
            vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let pipeline_info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .color_blend_state(&blend_state)
            .dynamic_state(&dynamic)
            .layout(self.pipeline_layout)
            .push_next(&mut rendering);
        let pipeline = match unsafe {
            device.create_graphics_pipelines(vk::PipelineCache::null(), &[pipeline_info], None)
        } {
            Ok(pipelines) => pipelines[0],
            Err((pipelines, error)) => {
                for pipeline in pipelines {
                    unsafe { device.destroy_pipeline(pipeline, None) };
                }
                return Err(error.into());
            }
        };
        Ok(pipeline)
    }
}

// Fixed Slang ABI. This checks compatibility with the host layout, not the
// semantics of arbitrary SPIR-V. Only trusted WM stages can be registered.
fn shader_words(bytes: &[u8], stage: ExecutionModel) -> Result<Vec<u32>> {
    let words = ash::util::read_spv(&mut Cursor::new(bytes))?;
    let module = rspirv::dr::load_words(&words).map_err(|e| format!("invalid SPIR-V: {e}"))?;
    Interface(&module).validate(stage)?;
    Ok(words)
}

#[derive(Debug, PartialEq)]
enum Slot {
    Parameters,
    VertexIndex,
    Position,
    Uv,
    Texture,
    Sampler,
    Color,
}

struct Interface<'a>(&'a Module);

impl Interface<'_> {
    fn validate(&self, stage: ExecutionModel) -> Result<()> {
        use Slot::*;
        let [entry] = self.0.entry_points.as_slice() else {
            return Err("shader must have exactly one entry point".into());
        };
        let [
            Operand::ExecutionModel(actual),
            Operand::IdRef(function),
            Operand::LiteralString(name),
            ids @ ..,
        ] = entry.operands.as_slice()
        else {
            return Err("invalid SPIR-V entry point".into());
        };
        let modes = &self.0.execution_modes;
        let fragment_mode = [
            Operand::IdRef(*function),
            Operand::ExecutionMode(ExecutionMode::OriginUpperLeft),
        ];
        let mut missing = match stage {
            ExecutionModel::Vertex if name == "vertexMain" && modes.is_empty() => {
                vec![Parameters, VertexIndex, Position, Uv]
            }
            ExecutionModel::Fragment
                if name == "fragmentMain"
                    && matches!(modes.as_slice(), [m] if m.operands == fragment_mode) =>
            {
                vec![Parameters, Texture, Sampler, Uv, Color, Position]
            }
            _ => return Err("shader entry name or execution mode does not match its stage".into()),
        };
        if *actual != stage {
            return Err("shader stage mismatch".into());
        }
        for var in self
            .0
            .types_global_values
            .iter()
            .filter(|v| v.class.opcode == Op::Variable)
        {
            let id = var.result_id.ok_or("shader variable missing ID")?;
            let Some(Operand::StorageClass(storage)) = var.operands.first() else {
                return Err("shader variable missing storage class".into());
            };
            let ptr = var.result_type.ok_or("shader variable missing type")?;
            let Some([Operand::StorageClass(class), Operand::IdRef(ty)]) =
                self.ty(ptr, Op::TypePointer)
            else {
                return Err("invalid shader variable pointer".into());
            };
            if storage != class
                || (matches!(class, StorageClass::Input | StorageClass::Output)
                    && !ids.contains(&Operand::IdRef(id)))
            {
                return Err("shader variable is incompatible with the entry point".into());
            }
            let slot = self.slot(stage, id, *storage, *ty).ok_or_else(|| {
                format!("unsupported {stage:?} shader variable %{id} ({storage:?})")
            })?;
            let index = missing
                .iter()
                .position(|s| s == &slot)
                .ok_or_else(|| format!("unexpected or duplicate {stage:?} binding {slot:?}"))?;
            missing.swap_remove(index);
        }
        if stage == ExecutionModel::Fragment && missing == [Position] {
            return Ok(());
        }
        if !missing.is_empty() {
            return Err(format!("missing {stage:?} bindings {missing:?}").into());
        }
        Ok(())
    }

    fn slot(&self, stage: ExecutionModel, id: u32, storage: StorageClass, ty: u32) -> Option<Slot> {
        use ExecutionModel::{Fragment, Vertex};
        use Operand::{BuiltIn as Builtin, LiteralBit32 as N};
        use StorageClass::{Input, Output, PushConstant, UniformConstant};
        match storage {
            PushConstant if self.push_block(ty) => Some(Slot::Parameters),
            UniformConstant if self.attr(id, D::DescriptorSet) == Some(&[N(0)]) => {
                match self.attr(id, D::Binding)? {
                    [N(0)] if self.sampled_image(ty) => Some(Slot::Texture),
                    [N(1)] if self.ty(ty, Op::TypeSampler) == Some(&[]) => Some(Slot::Sampler),
                    _ => None,
                }
            }
            Input | Output => match (
                stage,
                storage,
                self.attr(id, D::BuiltIn),
                self.attr(id, D::Location),
            ) {
                (Vertex, Input, Some([Builtin(BuiltIn::VertexIndex)]), None)
                    if self.ty(ty, Op::TypeInt) == Some(&[N(32), N(1)]) =>
                {
                    Some(Slot::VertexIndex)
                }
                (Vertex, Output, Some([Builtin(BuiltIn::Position)]), None)
                | (Fragment, Input, Some([Builtin(BuiltIn::FragCoord)]), None)
                    if self.vector(ty, 4) =>
                {
                    Some(Slot::Position)
                }
                (Vertex, Output, None, Some([N(0)])) | (Fragment, Input, None, Some([N(0)]))
                    if self.vector(ty, 4) =>
                {
                    Some(Slot::Uv)
                }
                (Fragment, Output, None, Some([N(0)])) if self.vector(ty, 4) => Some(Slot::Color),
                _ => None,
            },
            _ => None,
        }
    }

    fn ty(&self, id: u32, op: Op) -> Option<&[Operand]> {
        self.0
            .types_global_values
            .iter()
            .find(|i| i.result_id == Some(id) && i.class.opcode == op)
            .map(|i| i.operands.as_slice())
    }

    fn attr(&self, id: u32, attribute: D) -> Option<&[Operand]> {
        self.0
            .annotations
            .iter()
            .find_map(|a| match a.operands.as_slice() {
                [Operand::IdRef(target), Operand::Decoration(d), values @ ..]
                    if a.class.opcode == Op::Decorate && *target == id && *d == attribute =>
                {
                    Some(values)
                }
                _ => None,
            })
    }

    fn float(&self, id: u32) -> bool {
        self.ty(id, Op::TypeFloat) == Some(&[Operand::LiteralBit32(32)])
    }

    fn vector(&self, id: u32, length: u32) -> bool {
        matches!(self.ty(id, Op::TypeVector), Some([Operand::IdRef(scalar), Operand::LiteralBit32(n)])
            if *n == length && self.float(*scalar))
    }

    fn sampled_image(&self, id: u32) -> bool {
        use Operand::{IdRef, LiteralBit32 as N};
        use rspirv::spirv::{Dim, ImageFormat};
        matches!(self.ty(id, Op::TypeImage),
            Some([IdRef(scalar), Operand::Dim(Dim::Dim2D), N(0 | 2), N(0), N(0), N(1), Operand::ImageFormat(ImageFormat::Unknown)])
            if self.float(*scalar))
    }

    fn push_block(&self, id: u32) -> bool {
        use Operand::{Decoration, IdRef, LiteralBit32 as N};
        let offsets = [
            offset_of!(PushConstants, rect),
            offset_of!(PushConstants, uv01),
            offset_of!(PushConstants, uv23),
            offset_of!(PushConstants, color),
            offset_of!(PushConstants, viewport_time),
            offset_of!(PushConstants, parameters),
            offset_of!(PushConstants, from_rect),
            offset_of!(PushConstants, easing_y),
            offset_of!(PushConstants, opacity),
            offset_of!(PushConstants, flags),
        ];
        let Some(members) = self.ty(id, Op::TypeStruct) else {
            return false;
        };
        self.attr(id, D::Block).is_some()
            && members.len() == offsets.len()
            && members
                .iter()
                .zip(offsets)
                .enumerate()
                .all(|(i, (member, offset))| {
                    let IdRef(ty) = member else { return false };
                    let valid = if offset == offset_of!(PushConstants, opacity) {
                        self.float(*ty)
                    } else if offset == offset_of!(PushConstants, flags) {
                        self.ty(*ty, Op::TypeInt) == Some(&[N(32), N(0)])
                    } else if offset == offset_of!(PushConstants, easing_y) {
                        self.vector(*ty, 2)
                    } else {
                        self.vector(*ty, 4)
                    };
                    valid
                        && self.0.annotations.iter().any(|a| {
                            a.class.opcode == Op::MemberDecorate
                                && a.operands
                                    == [
                                        IdRef(id),
                                        N(i as u32),
                                        Decoration(D::Offset),
                                        N(offset as u32),
                                    ]
                        })
                })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_incompatible_shader_layout_before_pipeline_creation() -> Result<()> {
        let words = shader_words(
            &super::super::FADE_SHADER.fragment_spirv,
            ExecutionModel::Fragment,
        )?;
        let module = rspirv::dr::load_words(&words).expect("valid built-in fade shader");
        for decoration in [D::Binding, D::Offset, D::Location] {
            let mut invalid = module.clone();
            let annotation = invalid
                .annotations
                .iter_mut()
                .find(|a| a.operands.contains(&Operand::Decoration(decoration)))
                .expect("fade shader contains the tested decoration");
            *annotation
                .operands
                .last_mut()
                .expect("decoration has a value operand") = Operand::LiteralBit32(7);
            assert!(
                Interface(&invalid)
                    .validate(ExecutionModel::Fragment)
                    .is_err(),
                "{decoration:?} mismatch accepted"
            );
        }
        Ok(())
    }
}
