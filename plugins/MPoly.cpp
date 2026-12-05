#include "DistrhoPlugin.hpp"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <string>

extern "C" {
struct Instrument;
Instrument* mpoly_create(double sampleRate);
void mpoly_destroy(Instrument*);
void mpoly_reset(Instrument*);
void mpoly_parameters(Instrument*, uint32_t preset, float volume,
                      float cutoff, float resonance, float reverb,
                      uint32_t slopeA, uint32_t slopeB, double tempo);
void mpoly_midi(Instrument*, uint8_t status, uint8_t a, uint8_t b);
void mpoly_render(Instrument*, float* left, float* right, uint32_t frames);
uint32_t mpoly_preset_count();
const char* mpoly_preset_name(uint32_t index, std::size_t* length);
}

START_NAMESPACE_DISTRHO

namespace {
enum ParameterId { Preset, Volume, Cutoff, Resonance, Reverb, FilterA, FilterB, ParameterCount };

struct ParameterInfo {
    const char* name;
    const char* symbol;
    float initial;
    float minimum;
    float maximum;
};

constexpr ParameterInfo parameters[] = {
    {"Performance", "performance", 0.0f, 0.0f, 0.0f},
    {"Volume", "volume", 0.72f, 0.0f, 1.0f},
    {"Cutoff Trim", "cutoff_trim", 0.0f, -1.0f, 1.0f},
    {"Resonance Trim", "resonance_trim", 0.0f, -1.0f, 1.0f},
    {"Reverb Trim", "reverb_trim", 0.0f, -1.0f, 1.0f},
    {"Filter A Model", "filter_a_model", 0.0f, 0.0f, 2.0f},
    {"Filter B Model", "filter_b_model", 0.0f, 0.0f, 2.0f},
};

constexpr const char* filterModels[] = {"Preset Model", "Ladder 12 dB/oct", "Ladder 24 dB/oct"};

bool isChoice(uint32_t index)
{
    return index == Preset || index == FilterA || index == FilterB;
}

float maximum(uint32_t index)
{
    return index == Preset ? static_cast<float>(mpoly_preset_count() - 1)
                           : parameters[index].maximum;
}
}

class MPoly final : public Plugin {
public:
    MPoly()
        : Plugin(ParameterCount, mpoly_preset_count(), 0),
          instrument(mpoly_create(getSampleRate())),
          values()
    {
        for (uint32_t index = 0; index < ParameterCount; ++index)
            values[index].store(parameters[index].initial, std::memory_order_relaxed);
    }

    ~MPoly() override { mpoly_destroy(instrument); }

protected:
    const char* getLabel() const override { return "MPoly"; }
    const char* getDescription() const override { return "Polyphonic analog-modeling synthesizer"; }
    const char* getMaker() const override { return "Matsushiba"; }
    const char* getLicense() const override { return ""; }
    uint32_t getVersion() const override { return d_version(0, 1, 0); }

    void initParameter(uint32_t index, Parameter& parameter) override
    {
        const ParameterInfo& info = parameters[index];
        parameter.name = info.name;
        parameter.symbol = info.symbol;
        parameter.ranges.def = info.initial;
        parameter.ranges.min = info.minimum;
        parameter.ranges.max = maximum(index);
        parameter.hints = kParameterIsAutomatable;
        if (!isChoice(index))
            return;

        parameter.hints |= kParameterIsInteger;
        const uint32_t count = static_cast<uint32_t>(parameter.ranges.max) + 1;
        parameter.enumValues.count = static_cast<uint8_t>(count);
        parameter.enumValues.restrictedMode = true;
        parameter.enumValues.values = new ParameterEnumerationValue[count];
        for (uint32_t i = 0; i < count; ++i) {
            parameter.enumValues.values[i].value = static_cast<float>(i);
            if (index == Preset)
                initProgramName(i, parameter.enumValues.values[i].label);
            else
                parameter.enumValues.values[i].label = filterModels[i];
        }
    }

    void initProgramName(uint32_t index, String& name) override
    {
        std::size_t length = 0;
        const char* presetName = mpoly_preset_name(index, &length);
        name = std::string(presetName, length).c_str();
    }

    void loadProgram(uint32_t index) override
    {
        if (index >= mpoly_preset_count())
            return;
        for (uint32_t p = 0; p < ParameterCount; ++p)
            setParameterValue(p, p == Preset ? static_cast<float>(index) : parameters[p].initial);
    }

    float getParameterValue(uint32_t index) const override
    {
        return index < ParameterCount ? values[index].load(std::memory_order_relaxed) : 0.0f;
    }

    void setParameterValue(uint32_t index, float value) override
    {
        if (index >= ParameterCount || !std::isfinite(value))
            return;
        const float clamped = std::max(parameters[index].minimum, std::min(maximum(index), value));
        values[index].store(isChoice(index) ? std::round(clamped) : clamped,
                            std::memory_order_relaxed);
    }

    void activate() override { mpoly_reset(instrument); }

    void sampleRateChanged(double rate) override
    {
        mpoly_destroy(instrument);
        instrument = mpoly_create(rate);
    }

    void run(const float**, float** outputs, uint32_t frames,
             const MidiEvent* events, uint32_t eventCount) override
    {
        if (frames == 0)
            return;

        const TimePosition::BarBeatTick& bbt = getTimePosition().bbt;
        mpoly_parameters(instrument, static_cast<uint32_t>(getParameterValue(Preset)),
                         getParameterValue(Volume), getParameterValue(Cutoff),
                         getParameterValue(Resonance), getParameterValue(Reverb),
                         static_cast<uint32_t>(getParameterValue(FilterA)),
                         static_cast<uint32_t>(getParameterValue(FilterB)),
                         bbt.valid ? bbt.beatsPerMinute : 0.0);

        uint32_t cursor = 0;
        for (uint32_t index = 0; index < eventCount; ++index) {
            const MidiEvent& event = events[index];
            if (event.size < 2 || event.size > MidiEvent::kDataSize || event.frame > frames)
                continue;
            const uint8_t status = event.data[0];
            const uint8_t kind = status & 0xf0;
            if (kind < 0x80 || kind >= 0xf0 || (event.size == 2 && kind != 0xd0))
                continue;
            const uint32_t offset = std::max(cursor, event.frame);
            render(outputs, cursor, offset);
            cursor = offset;
            mpoly_midi(instrument, status, event.data[1], event.size > 2 ? event.data[2] : 0);
        }
        render(outputs, cursor, frames);
    }

private:
    void render(float** outputs, uint32_t begin, uint32_t end)
    {
        if (begin < end)
            mpoly_render(instrument, outputs[0] + begin, outputs[1] + begin, end - begin);
    }

    Instrument* instrument;
    std::array<std::atomic<float>, ParameterCount> values;
};

Plugin* createPlugin() { return new MPoly(); }

END_NAMESPACE_DISTRHO
