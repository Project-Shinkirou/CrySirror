// SPDX-License-Identifier: MPL-2.0
using System;
using Unity.Collections;
using Unity.Collections.LowLevel.Unsafe;
using Unity.Jobs;
using UnityEngine;
using UnityEngine.Rendering;

public static unsafe class BatchRendererLifecycle {
    private static BatchID batch;
    private static BatchMeshID mesh;
    private static BatchMaterialID material;
    private static int calls;
    private static int finished;
    public static int Finished() { return finished; }
    private static void Finish(IntPtr result) {
        if (result.ToInt64() == 300 + calls) ++finished;
    }
    public static BatchRendererGroup Create(BatchID b, BatchMeshID m, BatchMaterialID mat) {
        batch = b;
        mesh = m;
        material = mat;
        return new BatchRendererGroup(new BatchRendererGroupCreateInfo {
            cullingCallback = Cull, finishedCullingCallback = Finish, userContext = new IntPtr(73)
        });
    }
    private static JobHandle Cull(BatchRendererGroup owner, BatchCullingContext context,
        BatchCullingOutput output, IntPtr userContext) {
        if (userContext.ToInt64() != 73 || context.viewType != BatchCullingViewType.Camera ||
            context.cullingPlanes.Length != 6 || context.cullingSplits.Length != 1 ||
            context.cullingSplits[0].cullingPlaneCount != 6)
            throw new InvalidOperationException("wrong camera culling context");
        output.customCullingResult[0] = new IntPtr(300 + ++calls);
        var draw = default(BatchCullingOutputDrawCommands);
        draw.visibleInstanceCount = 3;
        draw.drawCommandCount = 1;
        draw.drawRangeCount = 1;
        draw.drawCommands = (BatchDrawCommand*)UnsafeUtility.Malloc(sizeof(BatchDrawCommand),16,Allocator.TempJob);
        draw.visibleInstances = (int*)UnsafeUtility.Malloc(12,16,Allocator.TempJob);
        draw.drawRanges = (BatchDrawRange*)UnsafeUtility.Malloc(sizeof(BatchDrawRange),16,Allocator.TempJob);
        draw.visibleInstances[0] = 99; // ignored prefix
        draw.visibleInstances[1] = 2;
        draw.visibleInstances[2] = 0;
        draw.drawCommands[0] = new BatchDrawCommand {
            batchID = batch, meshID = mesh, materialID = material, submeshIndex = 2,
            splitVisibilityMask = 1, visibleOffset = 1, visibleCount = 2
        };
        var filter = new BatchFilterSettings { renderingLayerMask = 1, layer = 3, receiveShadows = true };
        draw.drawRanges[0] = new BatchDrawRange { drawCommandsBegin = 0, drawCommandsCount = 1, filterSettings = filter };
        output.drawCommands[0] = draw;
        return default(JobHandle);
    }
}
