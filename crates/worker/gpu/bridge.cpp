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
        // Report decoder steps for background work as well as drafts.
        // The worker alone decides whether to publish a preview.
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

// Score a fixed target against a bounded batch of source variants.
#include <ctranslate2/scoring.h>
#include <cmath>

static std::vector<std::string> tokens(const char *text) {
    std::vector<std::string> result;
    std::string source(text);
    size_t i = 0;
    while (i < source.size()) {
        auto j = source.find('\x1f', i);
        result.emplace_back(source.substr(i, j - i));
        if (j == std::string::npos) break;
        i = j + 1;
    }
    return result;
}

extern "C" __declspec(dllexport) bool score_pairs(const char **inputs, size_t count,
                                                   const char *target, float *scores, size_t width) noexcept {
    try {
        if (!model || !inputs || !target || !scores || !count || count > 64 || !width || width > 128) return false;
        const auto output = tokens(target);
        if (output.size() != width) return false;
        std::vector<std::vector<std::string>> sources, targets;
        for (size_t i = 0; i < count; ++i) {
            if (!inputs[i]) return false;
            sources.emplace_back(tokens(inputs[i]));
            targets.emplace_back(output);
        }
        // Bound the number of target positions in a batch on smaller cards.
        const size_t batch = width <= 16 ? 16 : 256 / width;
        auto rows = model->score_batch(sources, targets, {}, batch);
        if (rows.size() != count) return false;
        for (const auto &row : rows) {
            if (row.tokens.size() < width || row.tokens_score.size() < width) return false;
            for (size_t i = 0; i < width; ++i) {
                if (row.tokens[i] != output[i] || !std::isfinite(row.tokens_score[i]))
                    return false;
                *scores++ = row.tokens_score[i];
            }
        }
        return true;
    } catch (...) {
        return false;
    }
}

extern "C" __declspec(dllexport) void release_model() noexcept {
    model.reset();
}
