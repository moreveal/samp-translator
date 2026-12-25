#include <ctranslate2/translator.h>
#include <ctranslate2/generation.h>
#include <memory>
#include <string>
#include <vector>

// The process owns the model until exit. Only UTF-8 token bytes cross the CRT boundary.
using Emit = void (*)(void *, const char *, size_t, bool);
static std::unique_ptr<ctranslate2::Translator> model;
extern "C" __declspec(dllexport) bool init_model() noexcept {
    try {
        model = std::make_unique<ctranslate2::Translator>(".", ctranslate2::Device::CUDA,
                                                          ctranslate2::ComputeType::INT8_FLOAT16);
        return true;
    }
#ifdef ST_ATTENTION_PROBE
    catch (const std::exception &error) {
        fprintf(stderr, "%s\n", error.what());
        return false;
    }
#endif
    catch (...) {
        return false;
    }
}
extern "C" __declspec(dllexport) bool infer(const char *pieces, size_t size, void *context, Emit emit,
                                            bool live) noexcept {
    try {
        std::vector<std::string> tokens;
        for (size_t i = 0, start = 0; i < size; ++i) {
            if (pieces[i] == 0) {
                tokens.emplace_back(pieces + start, i - start);
                start = i + 1;
            }
        }
        ctranslate2::TranslationOptions opts;
        opts.beam_size = 1;
        opts.max_decoding_length = 256;
        if (live)
            opts.callback = [&](ctranslate2::GenerationStepResult step) {
                emit(context, step.token.data(), step.token.size(), true);
                return false;
            };
#ifdef ST_ATTENTION_PROBE
        opts.return_attention = live;
        opts.callback = nullptr;
#endif
        auto output = model->translate_batch({tokens}, opts);
        if (output.empty() || output.front().hypotheses.empty())
            return false;
        auto &words = output.front().hypotheses.front();
        if (words.size() >= opts.max_decoding_length)
            return false;
#ifdef ST_ATTENTION_PROBE
        if (live && output.front().has_attention()) {
            for (const auto &row : output.front().attention.front())
                emit(context, reinterpret_cast<const char *>(row.data()), row.size() * sizeof(float), true);
        }
#endif
        for (auto &word : words)
            emit(context, word.data(), word.size(), false);
        return true;
    }
#ifdef ST_ATTENTION_PROBE
    catch (const std::exception &error) {
        fprintf(stderr, "%s\n", error.what());
        return false;
    }
#endif
    catch (...) {
        return false;
    }
}
