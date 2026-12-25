// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-draws` (D1169): one draw as a Direct3D layer records it, in five
// commands: vkCmdSetViewport, vkCmdSetScissor, vkCmdBindDescriptorSets,
// vkCmdPushConstants and vkCmdDraw, into a primary command buffer inside
// dynamic rendering without attachments. See bench_vk.h.

#include "bench_vk.h"

#ifndef BENCH_ID
#define BENCH_ID "vk-draws"
#endif
#define OPERATIONS 100000

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned value;
} VkOneFeature;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned vertexBindingDescriptionCount;
    const void *pVertexBindingDescriptions;
    unsigned vertexAttributeDescriptionCount;
    const void *pVertexAttributeDescriptions;
} VkPipelineVertexInputStateCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned topology;
    unsigned primitiveRestartEnable;
} VkPipelineInputAssemblyStateCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned depthClampEnable;
    unsigned rasterizerDiscardEnable;
    unsigned polygonMode;
    unsigned cullMode;
    unsigned frontFace;
    unsigned depthBiasEnable;
    float depthBias[3];
    float lineWidth;
} VkPipelineRasterizationStateCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned dynamicStateCount;
    const unsigned *pDynamicStates;
} VkPipelineDynamicStateCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned viewMask;
    unsigned colorAttachmentCount;
    const unsigned *pColorAttachmentFormats;
    unsigned depthAttachmentFormat;
    unsigned stencilAttachmentFormat;
} VkPipelineRenderingCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned stageCount;
    const VkPipelineShaderStageCreateInfo *pStages;
    const void *pVertexInputState;
    const void *pInputAssemblyState;
    const void *pTessellationState;
    const void *pViewportState;
    const void *pRasterizationState;
    const void *pMultisampleState;
    const void *pDepthStencilState;
    const void *pColorBlendState;
    const void *pDynamicState;
    VkHandle layout;
    VkHandle renderPass;
    unsigned subpass;
    VkHandle basePipelineHandle;
    int basePipelineIndex;
} VkGraphicsPipelineCreateInfo;

typedef struct {
    int x, y;
    unsigned width, height;
} VkRect2D;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    VkRect2D renderArea;
    unsigned layerCount;
    unsigned viewMask;
    unsigned colorAttachmentCount;
    const void *attachments[3];
} VkRenderingInfo;

typedef struct {
    unsigned stageFlags, offset, size;
} VkPushConstantRange;

// void main() { gl_Position = vec4(0, 0, 0, 1); } (SPIR-V 1.0)
static const unsigned VERTEX[] = {
    0x07230203, 0x00010000, 0x000d000b, 0x00000015, 0x00000000, 0x00020011, 0x00000001, 0x0006000b, 0x00000001,
    0x4c534c47, 0x6474732e, 0x3035342e, 0x00000000, 0x0003000e, 0x00000000, 0x00000001, 0x0006000f, 0x00000000,
    0x00000004, 0x6e69616d, 0x00000000, 0x0000000d, 0x00030047, 0x0000000b, 0x00000002, 0x00050048, 0x0000000b,
    0x00000000, 0x0000000b, 0x00000000, 0x00050048, 0x0000000b, 0x00000001, 0x0000000b, 0x00000001, 0x00050048,
    0x0000000b, 0x00000002, 0x0000000b, 0x00000003, 0x00050048, 0x0000000b, 0x00000003, 0x0000000b, 0x00000004,
    0x00020013, 0x00000002, 0x00030021, 0x00000003, 0x00000002, 0x00030016, 0x00000006, 0x00000020, 0x00040017,
    0x00000007, 0x00000006, 0x00000004, 0x00040015, 0x00000008, 0x00000020, 0x00000000, 0x0004002b, 0x00000008,
    0x00000009, 0x00000001, 0x0004001c, 0x0000000a, 0x00000006, 0x00000009, 0x0006001e, 0x0000000b, 0x00000007,
    0x00000006, 0x0000000a, 0x0000000a, 0x00040020, 0x0000000c, 0x00000003, 0x0000000b, 0x0004003b, 0x0000000c,
    0x0000000d, 0x00000003, 0x00040015, 0x0000000e, 0x00000020, 0x00000001, 0x0004002b, 0x0000000e, 0x0000000f,
    0x00000000, 0x0004002b, 0x00000006, 0x00000010, 0x00000000, 0x0004002b, 0x00000006, 0x00000011, 0x3f800000,
    0x0007002c, 0x00000007, 0x00000012, 0x00000010, 0x00000010, 0x00000010, 0x00000011, 0x00040020, 0x00000013,
    0x00000003, 0x00000007, 0x00050036, 0x00000002, 0x00000004, 0x00000000, 0x00000003, 0x000200f8, 0x00000005,
    0x00050041, 0x00000013, 0x00000014, 0x0000000d, 0x0000000f, 0x0003003e, 0x00000014, 0x00000012, 0x000100fd,
    0x00010038,
};

static VkOneFeature dynamic_rendering = {1000044003, 0, 1};
static VkPipelineVertexInputStateCreateInfo vertex_input = {19};
static VkPipelineInputAssemblyStateCreateInfo assembly = {20, 0, 0, 3};
static VkPipelineRasterizationStateCreateInfo raster = {23, 0, 0, 0, 1, 0, 0, 0, 0, {0}, 1.0f};
static const unsigned states[] = {0, 1}; // VIEWPORT, SCISSOR
static VkPipelineDynamicStateCreateInfo dynamic = {27, 0, 0, 2, states};
static VkPipelineRenderingCreateInfo targets = {1000044002};
static VkPipelineShaderStageCreateInfo stage;
static VkGraphicsPipelineCreateInfo gpci;
static VkRenderingInfo rendering = {1000044000, 0, 0, {0, 0, 1280, 720}, 1};
static VkPushConstantRange range = {1, 0, 64};
static const VkRect2D scissor = {0, 0, 1280, 720};
static const float constants[16];

void entry(void) {
    vk_api_minor = 3;
    vk_device_next = &dynamic_rendering;
    struct vk_bench b = vk_setup();
    smci.codeSize = sizeof VERTEX;
    smci.pCode = VERTEX;
    VkHandle module = 0, layout = 0, pipeline = 0;
    vk_check(((PFN_Create)need(b.gdpa, b.device, "vkCreateShaderModule"))(b.device, &smci, 0, &module),
             "vkCreateShaderModule");
    // vk_setup's set layout, with push constants.
    plci.pushConstantRangeCount = 1;
    plci.pPushConstantRanges = &range;
    plci.pSetLayouts = &b.set_layout;
    vk_check(((PFN_Create)need(b.gdpa, b.device, "vkCreatePipelineLayout"))(b.device, &plci, 0, &layout),
             "vkCreatePipelineLayout");
    stage.sType = 18;
    stage.stage = 1; // VERTEX
    stage.module = module;
    stage.pName = "main";
    gpci.sType = 28;
    gpci.pNext = &targets;
    gpci.stageCount = 1;
    gpci.pStages = &stage;
    gpci.pVertexInputState = &vertex_input;
    gpci.pInputAssemblyState = &assembly;
    gpci.pRasterizationState = &raster;
    gpci.pDynamicState = &dynamic;
    gpci.layout = layout;
    gpci.basePipelineIndex = -1;
    VkResult(VKAPI * create)(VkDispatchable, VkHandle, unsigned, const VkGraphicsPipelineCreateInfo *, const void *,
                             VkHandle *) = (void *)need(b.gdpa, b.device, "vkCreateGraphicsPipelines");
    vk_check(create(b.device, 0, 1, &gpci, 0, &pipeline), "vkCreateGraphicsPipelines");
    void(VKAPI * begin_rendering)(VkDispatchable, const VkRenderingInfo *) =
        (void *)need(b.gdpa, b.device, "vkCmdBeginRendering");
    void(VKAPI * end_rendering)(VkDispatchable) = (void *)need(b.gdpa, b.device, "vkCmdEndRendering");
    void(VKAPI * set_scissor)(VkDispatchable, unsigned, unsigned, const VkRect2D *) =
        (void *)need(b.gdpa, b.device, "vkCmdSetScissor");
    void(VKAPI * push)(VkDispatchable, VkHandle, unsigned, unsigned, unsigned, const void *) =
        (void *)need(b.gdpa, b.device, "vkCmdPushConstants");
    void(VKAPI * draw)(VkDispatchable, unsigned, unsigned, unsigned, unsigned) =
        (void *)need(b.gdpa, b.device, "vkCmdDraw");

    vk_begin(&b);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS / BATCH; i++) {
        begin_rendering(b.cb, &rendering);
        b.bind_pipeline(b.cb, 0, pipeline); // GRAPHICS
        for (int k = 0; k < BATCH; k++) {
            b.set_viewport(b.cb, 0, 1, &viewport);
            set_scissor(b.cb, 0, 1, &scissor);
            b.bind_sets(b.cb, 0, layout, 0, 1, &b.set, 0, 0);
            push(b.cb, layout, 1, 0, sizeof constants, constants);
            draw(b.cb, 3, 1, 0, 0);
        }
        end_rendering(b.cb);
        checked += vk_rebegin(&b, BATCH);
    }
    LONGLONG end = bench_now();
    bench_report(BENCH_ID, OPERATIONS, frequency, start, end, checked);
}
