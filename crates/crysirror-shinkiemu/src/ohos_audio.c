// SPDX-License-Identifier: MPL-2.0
#include <ohaudio/native_audiorenderer.h>
#include <ohaudio/native_audiostreambuilder.h>
#include <stdint.h>
#include <string.h>

typedef void (*Fill)(const void *context, int32_t *samples, size_t count);
typedef void (*ReportError)(const void *context, int32_t error);

typedef struct {
    const void *context;
    Fill fill;
    ReportError report_error;
} Callback;

static int32_t fill(OH_AudioRenderer *renderer, void *context, void *buffer, int32_t length) {
    (void)renderer;
    if (!buffer || length <= 0) return 0;
    if (length % sizeof(int32_t) || (uintptr_t)buffer % _Alignof(int32_t)) {
        memset(buffer, 0, (size_t)length);
    } else {
        const Callback *callback = context;
        callback->fill(callback->context, buffer, (size_t)length / sizeof(int32_t));
    }
    return 0;
}

static int32_t on_error(OH_AudioRenderer *renderer, void *context, OH_AudioStream_Result error) {
    (void)renderer;
    const Callback *callback = context;
    callback->report_error(callback->context, (int32_t)error);
    return 0;
}

int32_t crysirror_ohos_pcm_open(OH_AudioRenderer **out, const Callback *callback, int32_t rate, int32_t channels) {
    OH_AudioStreamBuilder *builder = NULL;
    OH_AudioRenderer *renderer = NULL;
    const OH_AudioRenderer_Callbacks callbacks = {
        .OH_AudioRenderer_OnWriteData = fill,
        .OH_AudioRenderer_OnError = on_error,
    };
    OH_AudioStream_Result status = OH_AudioStreamBuilder_Create(&builder, AUDIOSTREAM_TYPE_RENDERER);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioStreamBuilder_SetSamplingRate(builder, rate);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioStreamBuilder_SetChannelCount(builder, channels);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioStreamBuilder_SetSampleFormat(builder, AUDIOSTREAM_SAMPLE_S32LE);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioStreamBuilder_SetRendererInfo(builder, AUDIOSTREAM_USAGE_GAME);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioStreamBuilder_SetRendererCallback(builder, callbacks, (void *)callback);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioStreamBuilder_GenerateRenderer(builder, &renderer);
    if (builder) OH_AudioStreamBuilder_Destroy(builder);
    if (status == AUDIOSTREAM_SUCCESS) status = OH_AudioRenderer_Start(renderer);
    if (status == AUDIOSTREAM_SUCCESS) *out = renderer;
    else if (renderer) OH_AudioRenderer_Release(renderer);
    return (int32_t)status;
}

void crysirror_ohos_pcm_close(OH_AudioRenderer *renderer) {
    OH_AudioRenderer_Stop(renderer);
    OH_AudioRenderer_Release(renderer);
}
