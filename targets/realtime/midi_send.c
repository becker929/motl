/* Sends MIDI to a virtual destination, for check.py's realtime checks.
 *
 *     midi_send NAME < messages
 *
 * Waits up to five seconds for a destination called NAME to appear, then
 * reads lines of `MILLISECONDS STATUS FIRST SECOND` (decimal) and sends each
 * that many milliseconds after the destination appeared. Prints `sent N`. */
#include <CoreMIDI/CoreMIDI.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec * 1000.0 + (double)t.tv_nsec / 1e6;
}

static MIDIEndpointRef find(CFStringRef name) {
    for (ItemCount i = 0; i < MIDIGetNumberOfDestinations(); i++) {
        MIDIEndpointRef e = MIDIGetDestination(i);
        CFStringRef s = NULL;
        int same = 0;
        if (MIDIObjectGetStringProperty(e, kMIDIPropertyName, &s) == noErr && s) {
            same = CFStringCompare(s, name, 0) == kCFCompareEqualTo;
            CFRelease(s);
        }
        if (same) return e;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: midi_send NAME < messages\n");
        return 2;
    }
    CFStringRef name = CFStringCreateWithCString(NULL, argv[1], kCFStringEncodingUTF8);
    MIDIClientRef client;
    MIDIPortRef port;
    if (!name || MIDIClientCreateWithBlock(CFSTR("midi_send"), &client, NULL) != noErr ||
        MIDIOutputPortCreate(client, CFSTR("out"), &port) != noErr) {
        printf("no MIDI\n");
        return 1;
    }
    MIDIEndpointRef destination = 0;
    double start = now();
    while (!(destination = find(name))) {
        if (now() - start > 5000) {
            printf("no destination %s\n", argv[1]);
            return 1;
        }
        usleep(10000);
    }
    start = now();
    unsigned ms, status, first, second;
    int sent = 0;
    while (scanf("%u %u %u %u", &ms, &status, &first, &second) == 4) {
        double wait = start + ms - now();
        if (wait > 0) usleep((useconds_t)(wait * 1000));
        MIDIEventList list;
        MIDIEventPacket *p = MIDIEventListInit(&list, kMIDIProtocol_1_0);
        UInt32 word = 0x20000000u | (status & 0xFF) << 16 | (first & 0x7F) << 8 | (second & 0x7F);
        p = MIDIEventListAdd(&list, sizeof list, p, 0, 1, &word);
        if (p && MIDISendEventList(port, destination, &list) == noErr) sent++;
    }
    printf("sent %d\n", sent);
    MIDIClientDispose(client);
    return 0;
}
