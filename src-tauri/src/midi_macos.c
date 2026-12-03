#include <CoreMIDI/CoreMIDI.h>

extern void molti_midi_message(void *, const uint8_t *, size_t);

typedef struct {
    MIDIClientRef client;
    MIDIPortRef port;
    MIDIEndpointRef source;
} MoltiMidi;

static void read_midi(const MIDIPacketList *list, void *context, void *source) {
    (void)source;
    const MIDIPacket *packet = &list->packet[0];
    for (UInt32 i = 0; i < list->numPackets; ++i) {
        molti_midi_message(context, packet->data, packet->length);
        packet = MIDIPacketNext(packet);
    }
}

size_t molti_midi_count(void) { return MIDIGetNumberOfSources(); }

uint32_t molti_midi_source(size_t index) { return MIDIGetSource(index); }

bool molti_midi_name(uint32_t endpoint, char *buffer, size_t capacity) {
    CFStringRef name = NULL;
    if (MIDIObjectGetStringProperty(endpoint, kMIDIPropertyDisplayName, &name) != noErr || !name)
        return false;
    bool result = CFStringGetCString(name, buffer, capacity, kCFStringEncodingUTF8);
    CFRelease(name);
    return result;
}

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
int molti_midi_open(MoltiMidi *midi, uint32_t source, void *context) {
    OSStatus result = MIDIClientCreate(CFSTR("M-poly"), NULL, NULL, &midi->client);
    if (result) return result;
    result = MIDIInputPortCreate(midi->client, CFSTR("Performance"), read_midi, context, &midi->port);
    if (!result) result = MIDIPortConnectSource(midi->port, source, NULL);
    if (result) {
        if (midi->port) MIDIPortDispose(midi->port);
        MIDIClientDispose(midi->client);
        return result;
    }
    midi->source = source;
    return noErr;
}
#pragma clang diagnostic pop

void molti_midi_close(MoltiMidi *midi) {
    MIDIPortDisconnectSource(midi->port, midi->source);
    MIDIPortDispose(midi->port);
    MIDIClientDispose(midi->client);
}
