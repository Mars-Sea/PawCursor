// Read-only macOS sampler. Compile as a dylib, outside the process under test.
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <IOKit/IOKitLib.h>
#include <libproc.h>
#include <mach/mach_time.h>
#include <stdio.h>

typedef struct {
    uint64_t cpu_ns, footprint, rss, peak_footprint, wakeups, idle_wakeups,
             energy_nj, cycles, instructions, switches, threads;
} Metrics;

// The application's refresh estimate is captured at startup. Check the
// desktop separately to flag mode changes during a long measurement.
double screen_hz(void) {
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(CGMainDisplayID());
    if (!mode) return 0;
    double hz = CGDisplayModeGetRefreshRate(mode);
    CGDisplayModeRelease(mode);
    return hz;
}

int screen_awake(void) {
    CGDirectDisplayID display = CGMainDisplayID();
    return CGDisplayIsActive(display) && !CGDisplayIsAsleep(display);
}

// An active display can still have a screen-sized overlay above the pet.
// This is a warning, not proof of occlusion. Ignore names and window owners.
int screen_overlay(void) {
    CGRect display = CGDisplayBounds(CGMainDisplayID());
    CFArrayRef windows = CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
    if (!windows) return -1;
    int result = 0;
    for (CFIndex i = 0; i < CFArrayGetCount(windows); i++) {
        CFDictionaryRef info = CFArrayGetValueAtIndex(windows, i);
        CFNumberRef value = CFDictionaryGetValue(info, kCGWindowLayer);
        int level;
        // Keep in sync with LEVEL in src/platform/macos.rs.
        if (!value || !CFNumberGetValue(value, kCFNumberIntType, &level) || level <= 2001) continue;
        CFDictionaryRef bounds = CFDictionaryGetValue(info, kCGWindowBounds);
        CGRect rect;
        if (bounds && CGRectMakeWithDictionaryRepresentation(bounds, &rect)
            && CGRectContainsRect(rect, display)) {
            result = 1;
            break;
        }
    }
    CFRelease(windows);
    return result;
}

int measure(int pid, Metrics *out) {
    struct rusage_info_v6 r = {0};
    if (proc_pid_rusage(pid, RUSAGE_INFO_V6, (rusage_info_t *)&r)) return -1;
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    struct proc_taskinfo task = {0};
    proc_pidinfo(pid, PROC_PIDTASKINFO, 0, &task, sizeof(task));
    *out = (Metrics){
        (uint64_t)((double)(r.ri_user_time + r.ri_system_time) * tb.numer / tb.denom),
        r.ri_phys_footprint, r.ri_resident_size, r.ri_lifetime_max_phys_footprint,
        r.ri_interrupt_wkups, r.ri_pkg_idle_wkups, r.ri_energy_nj,
        r.ri_cycles, r.ri_instructions, (uint32_t)task.pti_csw, task.pti_threadnum
    };
    return 0;
}

// Apple GPU driver diagnostics. Not a stable API. Missing values remain -1.
// Limit property reads to the two target PIDs. No window titles or input data.
void metal_time(int app, int server, int64_t out[2]) {
    out[0] = out[1] = -1;
    io_iterator_t it;
    io_service_t device = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOAccelerator"));
    if (!device) return;
    kern_return_t result = IORegistryEntryGetChildIterator(device, kIOServicePlane, &it);
    IOObjectRelease(device);
    if (result != KERN_SUCCESS) return;
    io_object_t client;
    while ((client = IOIteratorNext(it))) {
        if (!IOObjectConformsTo(client, "AGXDeviceUserClient")) {
            IOObjectRelease(client);
            continue;
        }
        CFTypeRef owner = IORegistryEntryCreateCFProperty(client, CFSTR("IOUserClientCreator"), NULL, 0);
        char name[1024];
        int pid = -1;
        if (owner && CFGetTypeID(owner) == CFStringGetTypeID() &&
            CFStringGetCString(owner, name, sizeof(name), kCFStringEncodingUTF8))
            sscanf(name, "pid %d,", &pid);
        if (owner) CFRelease(owner);
        if (pid > 0 && (pid == app || pid == server)) {
            CFArrayRef usage = IORegistryEntryCreateCFProperty(client, CFSTR("AppUsage"), NULL, 0);
            if (usage && CFGetTypeID(usage) == CFArrayGetTypeID()) {
                for (CFIndex i = 0; i < CFArrayGetCount(usage); i++) {
                    CFDictionaryRef entry = CFArrayGetValueAtIndex(usage, i);
                    if (CFGetTypeID(entry) != CFDictionaryGetTypeID()) continue;
                    CFNumberRef value = CFDictionaryGetValue(entry, CFSTR("accumulatedGPUTime"));
                    int64_t ns;
                    if (value && CFGetTypeID(value) == CFNumberGetTypeID() &&
                        CFNumberGetValue(value, kCFNumberSInt64Type, &ns)) {
                        int idx = pid == server;
                        if (out[idx] < 0) out[idx] = 0;
                        out[idx] += ns;
                    }
                }
            }
            if (usage) CFRelease(usage);
        }
        IOObjectRelease(client);
    }
    IOObjectRelease(it);
}
