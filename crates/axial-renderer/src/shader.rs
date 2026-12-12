use std::mem::size_of;

use ash::{vk, vk::Handle};
use rspirv::{
    dr::{Instruction, Module, Operand},
    spirv,
};

use super::{COLOR_FORMAT, PushConstants, Renderer, Result};

impl Renderer {
    pub(super) fn create_pipeline(
        &mut self,
        vertex_bytes: &[u8],
        fragment_bytes: &[u8],
    ) -> Result<()> {
        let device = &self.vulkan.device;
        let vertex_words = spirv(vertex_bytes)?;
        let fragment_words = spirv(fragment_bytes)?;
        validate(&vertex_words, spirv::ExecutionModel::Vertex)?;
        validate(&fragment_words, spirv::ExecutionModel::Fragment)?;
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
        result
    }

    fn create_graphics_pipeline(
        &mut self,
        vertex: vk::ShaderModule,
        fragment: vk::ShaderModule,
    ) -> Result<()> {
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
        self.pipelines.push(pipeline);
        Ok(())
    }
}

fn spirv(bytes: &[u8]) -> Result<Vec<u32>> {
    if !bytes.len().is_multiple_of(size_of::<u32>()) {
        return Err("shader has an invalid SPIR-V byte length".into());
    }
    let (words, _) = bytes.as_chunks::<4>();
    let words: Vec<_> = words.iter().map(|word| u32::from_le_bytes(*word)).collect();
    if words.first() != Some(&0x0723_0203) {
        return Err("shader does not contain valid SPIR-V".into());
    }
    Ok(words)
}

fn validate(words: &[u32], stage: spirv::ExecutionModel) -> Result<()> {
    let module = rspirv::dr::load_words(words).map_err(|e| format!("invalid SPIR-V: {e}"))?;
    let entry = match module.entry_points.as_slice() {
        [entry] => entry,
        _ => return Err("shader must declare exactly one entry point".into()),
    };
    if entry.operands.first() != Some(&Operand::ExecutionModel(stage))
        || entry.operands.get(2)
            != Some(&Operand::LiteralString(match stage {
                spirv::ExecutionModel::Vertex => "vertexMain".to_owned(),
                _ => "fragmentMain".to_owned(),
            }))
    {
        return Err("shader entry point does not match its required stage and name".into());
    }

    let types: std::collections::HashMap<_, _> = module
        .types_global_values
        .iter()
        .filter_map(|inst| inst.result_id.map(|id| (id, inst)))
        .collect();
    let variables: Vec<_> = module
        .types_global_values
        .iter()
        .filter(|inst| inst.class.opname == "Variable")
        .collect();
    let decorations = Decorations::new(&module);

    let push_constants: Vec<_> = variables
        .iter()
        .filter(|v| storage(v) == Some(spirv::StorageClass::PushConstant))
        .collect();
    if push_constants.len() != 1 {
        return Err(format!(
            "{} shader must use exactly one fixed push-constant block (found {})",
            stage_name(stage),
            push_constants.len()
        )
        .into());
    }
    let push_ptr =
        pointer_type(&types, push_constants[0]).ok_or("invalid push-constant pointer")?;
    let members = type_operands(&types, push_ptr, "TypeStruct")?;
    let expected = [
        Shape::Vector(4),
        Shape::Vector(4),
        Shape::Vector(4),
        Shape::Vector(4),
        Shape::Vector(4),
        Shape::Vector(4),
        Shape::Uint,
    ];
    let offsets = [0, 16, 32, 48, 64, 80, 96];
    if members.len() != expected.len()
        || !decorations.has(push_ptr, spirv::Decoration::Block)
        || members.iter().zip(expected).any(|(member, shape)| {
            let Operand::IdRef(ty) = member else {
                return true;
            };
            !matches_shape(&types, *ty, shape)
        })
        || offsets
            .iter()
            .enumerate()
            .any(|(i, &offset)| decorations.member_offset(push_ptr, i as u32) != Some(offset))
    {
        return Err("shader push-constant layout does not match the renderer interface".into());
    }

    let mut descriptors = Vec::new();
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut builtins = Vec::new();
    for variable in &variables {
        let Some(id) = variable.result_id else {
            continue;
        };
        let Some(storage) = storage(variable) else {
            continue;
        };
        let pointee = pointer_type(&types, variable).ok_or("invalid shader variable pointer")?;
        match storage {
            spirv::StorageClass::PushConstant => {}
            spirv::StorageClass::UniformConstant => {
                let set = decorations
                    .get(id, spirv::Decoration::DescriptorSet)
                    .unwrap_or(0);
                let binding = decorations
                    .get(id, spirv::Decoration::Binding)
                    .ok_or("descriptor lacks a binding")?;
                descriptors.push((set, binding, pointee));
            }
            spirv::StorageClass::Input | spirv::StorageClass::Output => {
                if let Some(location) = decorations.get(id, spirv::Decoration::Location) {
                    let shape = if matches_shape(&types, pointee, Shape::Vector(2)) {
                        2
                    } else if matches_shape(&types, pointee, Shape::Vector(4)) {
                        4
                    } else {
                        0
                    };
                    let item = (location, shape);
                    if storage == spirv::StorageClass::Input {
                        inputs.push(item)
                    } else {
                        outputs.push(item)
                    }
                } else if let Some(builtin) = decorations.builtin(id) {
                    builtins.push((storage, builtin));
                } else {
                    return Err(
                        "shader stage interface variable has neither Location nor BuiltIn".into(),
                    );
                }
            }
            _ => return Err("shader declares unsupported writable or uniform resources".into()),
        }
    }

    let valid_io = match stage {
        spirv::ExecutionModel::Vertex => {
            inputs.is_empty()
                && outputs == [(0, 2)]
                && builtins.contains(&(spirv::StorageClass::Input, spirv::BuiltIn::VertexIndex))
                && builtins.contains(&(spirv::StorageClass::Output, spirv::BuiltIn::Position))
                && builtins.len() == 2
                && builtin_variable(
                    &variables,
                    &decorations,
                    &types,
                    spirv::StorageClass::Input,
                    spirv::BuiltIn::VertexIndex,
                    Shape::Int,
                )
                && builtin_types(
                    &variables,
                    &decorations,
                    &types,
                    spirv::StorageClass::Output,
                    spirv::BuiltIn::Position,
                )
        }
        spirv::ExecutionModel::Fragment => {
            inputs == [(0, 2)] && outputs == [(0, 4)] && builtins.is_empty()
        }
        _ => false,
    };
    if !valid_io {
        return Err("shader stage locations do not match the renderer interface".into());
    }

    let valid_descriptors = if stage == spirv::ExecutionModel::Fragment {
        descriptors.len() == 2
            && descriptors
                .iter()
                .any(|&(set, binding, ty)| set == 0 && binding == 0 && is_image(&types, ty))
            && descriptors.iter().any(|&(set, binding, ty)| {
                set == 0 && binding == 1 && is_type(&types, ty, "TypeSampler")
            })
    } else {
        descriptors.is_empty()
    };
    if !valid_descriptors {
        return Err(
            "shader descriptors do not match sampled image binding 0 and sampler binding 1".into(),
        );
    }
    Ok(())
}

fn stage_name(stage: spirv::ExecutionModel) -> &'static str {
    match stage {
        spirv::ExecutionModel::Vertex => "vertex",
        spirv::ExecutionModel::Fragment => "fragment",
        _ => "unsupported",
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Float,
    Vector(u32),
    Uint,
    Int,
}

fn operand_id(inst: &Instruction, index: usize) -> Option<u32> {
    match inst.operands.get(index)? {
        Operand::IdRef(id) => Some(*id),
        _ => None,
    }
}

fn storage(inst: &Instruction) -> Option<spirv::StorageClass> {
    match inst.operands.first()? {
        Operand::StorageClass(class) => Some(*class),
        _ => None,
    }
}

fn pointer_type(
    types: &std::collections::HashMap<u32, &Instruction>,
    variable: &Instruction,
) -> Option<u32> {
    let ptr = types.get(&variable.result_type?)?;
    (ptr.class.opname == "TypePointer")
        .then(|| operand_id(ptr, 1))
        .flatten()
}

fn type_operands<'a>(
    types: &std::collections::HashMap<u32, &'a Instruction>,
    id: u32,
    name: &str,
) -> Result<&'a [Operand]> {
    let ty = types.get(&id).ok_or("missing shader type")?;
    if ty.class.opname != name {
        return Err("shader type does not match renderer interface".into());
    }
    Ok(&ty.operands)
}

fn is_type(types: &std::collections::HashMap<u32, &Instruction>, id: u32, name: &str) -> bool {
    types.get(&id).is_some_and(|ty| ty.class.opname == name)
}

fn builtin_variable(
    variables: &[&Instruction],
    decorations: &Decorations,
    types: &std::collections::HashMap<u32, &Instruction>,
    class: spirv::StorageClass,
    builtin: spirv::BuiltIn,
    shape: Shape,
) -> bool {
    variables.iter().any(|v| {
        storage(v) == Some(class)
            && v.result_id
                .is_some_and(|id| decorations.builtin(id) == Some(builtin))
            && pointer_type(types, v).is_some_and(|ty| matches_shape(types, ty, shape))
    })
}

fn matches_shape(
    types: &std::collections::HashMap<u32, &Instruction>,
    id: u32,
    shape: Shape,
) -> bool {
    let Some(ty) = types.get(&id) else {
        return false;
    };
    match shape {
        Shape::Float => {
            ty.class.opname == "TypeFloat"
                && ty.operands.first() == Some(&Operand::LiteralBit32(32))
        }
        Shape::Uint => {
            ty.class.opname == "TypeInt"
                && ty.operands.first() == Some(&Operand::LiteralBit32(32))
                && ty.operands.get(1) == Some(&Operand::LiteralBit32(0))
        }
        Shape::Int => {
            ty.class.opname == "TypeInt"
                && ty.operands.first() == Some(&Operand::LiteralBit32(32))
                && ty.operands.get(1) == Some(&Operand::LiteralBit32(1))
        }
        Shape::Vector(n) => {
            ty.class.opname == "TypeVector"
                && ty.operands.get(1) == Some(&Operand::LiteralBit32(n))
                && operand_id(ty, 0).is_some_and(|scalar| {
                    types.get(&scalar).is_some_and(|s| {
                        s.class.opname == "TypeFloat"
                            && s.operands.first() == Some(&Operand::LiteralBit32(32))
                    })
                })
        }
    }
}

fn is_image(types: &std::collections::HashMap<u32, &Instruction>, id: u32) -> bool {
    let Some(ty) = types.get(&id) else {
        return false;
    };
    ty.class.opname == "TypeImage"
        && operand_id(ty, 0).is_some_and(|scalar| matches_shape(types, scalar, Shape::Float))
        && ty.operands.get(1) == Some(&Operand::Dim(spirv::Dim::Dim2D))
        && matches!(ty.operands.get(2), Some(Operand::LiteralBit32(0 | 2)))
        && ty.operands.get(3) == Some(&Operand::LiteralBit32(0))
        && ty.operands.get(4) == Some(&Operand::LiteralBit32(0))
        && ty.operands.get(5) == Some(&Operand::LiteralBit32(1))
}

fn builtin_types(
    variables: &[&Instruction],
    decorations: &Decorations,
    types: &std::collections::HashMap<u32, &Instruction>,
    class: spirv::StorageClass,
    builtin: spirv::BuiltIn,
) -> bool {
    variables.iter().any(|v| {
        storage(v) == Some(class)
            && v.result_id
                .is_some_and(|id| decorations.builtin(id) == Some(builtin))
            && pointer_type(types, v).is_some_and(|ty| matches_shape(types, ty, Shape::Vector(4)))
    })
}

struct Decorations {
    values: std::collections::HashMap<(u32, spirv::Decoration), u32>,
    builtins: std::collections::HashMap<u32, spirv::BuiltIn>,
    offsets: std::collections::HashMap<(u32, u32), u32>,
    markers: std::collections::HashSet<(u32, spirv::Decoration)>,
}

impl Decorations {
    fn new(module: &Module) -> Self {
        let mut out = Self {
            values: Default::default(),
            builtins: Default::default(),
            offsets: Default::default(),
            markers: Default::default(),
        };
        for annotation in &module.annotations {
            match annotation.class.opname {
                "Decorate" => {
                    let Some(target) = operand_id(annotation, 0) else {
                        continue;
                    };
                    let Some(Operand::Decoration(decoration)) = annotation.operands.get(1) else {
                        continue;
                    };
                    out.markers.insert((target, *decoration));
                    match (decoration, annotation.operands.get(2)) {
                        (spirv::Decoration::BuiltIn, Some(Operand::BuiltIn(value))) => {
                            out.builtins.insert(target, *value);
                        }
                        (decoration, Some(Operand::LiteralBit32(value))) => {
                            out.values.insert((target, *decoration), *value);
                        }
                        _ => {}
                    }
                }
                "MemberDecorate" => {
                    if let (
                        Some(target),
                        Some(Operand::LiteralBit32(member)),
                        Some(Operand::Decoration(spirv::Decoration::Offset)),
                        Some(Operand::LiteralBit32(offset)),
                    ) = (
                        operand_id(annotation, 0),
                        annotation.operands.get(1),
                        annotation.operands.get(2),
                        annotation.operands.get(3),
                    ) {
                        out.offsets.insert((target, *member), *offset);
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn get(&self, id: u32, decoration: spirv::Decoration) -> Option<u32> {
        self.values.get(&(id, decoration)).copied()
    }
    fn has(&self, id: u32, decoration: spirv::Decoration) -> bool {
        self.markers.contains(&(id, decoration))
    }
    fn builtin(&self, id: u32) -> Option<spirv::BuiltIn> {
        self.builtins.get(&id).copied()
    }
    fn member_offset(&self, id: u32, member: u32) -> Option<u32> {
        self.offsets.get(&(id, member)).copied()
    }
}
