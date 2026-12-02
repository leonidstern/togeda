#include "Workgroup.h"

#include "AudioPriority.h"

#if defined(__APPLE__)
#include <mach/mach.h>
#include <os/workgroup.h>
#include <servers/bootstrap.h>
#include <unistd.h>

#include <mutex>
#include <thread>
#endif

namespace bridge::workgroup {

#if defined(__APPLE__)
namespace {

constexpr mach_msg_id_t kAsk = 0x74677767;  // 'tgwg'

struct Ask {
    mach_msg_header_t header;
};
struct Answer {
    mach_msg_header_t header;
    mach_msg_body_t body;
    mach_msg_port_descriptor_t port;  // a send right to the workgroup, or MACH_PORT_NULL
    double period;
};
struct AskIn {
    Ask ask;
    mach_msg_trailer_t trailer;
};
struct AnswerIn {
    Answer answer;
    mach_msg_trailer_t trailer;
};

void answerLoop(mach_port_t service) {
    for (;;) {
        AskIn in{};
        if (mach_msg(&in.ask.header, MACH_RCV_MSG, 0, sizeof in, service, MACH_MSG_TIMEOUT_NONE, MACH_PORT_NULL) != MACH_MSG_SUCCESS)
            continue;
        const mach_port_t reply = in.ask.header.msgh_remote_port;
        if (in.ask.header.msgh_id != kAsk || reply == MACH_PORT_NULL) {
            mach_msg_destroy(&in.ask.header);
            continue;
        }
        mach_port_t port = MACH_PORT_NULL;
        if (void* wg = audio_priority::takeDeviceWorkgroup()) {
            if (__builtin_available(macOS 11.0, *))
                if (os_workgroup_copy_port(static_cast<os_workgroup_t>(wg), &port) != 0) port = MACH_PORT_NULL;
            os_release(static_cast<os_workgroup_t>(wg));
        }
        Answer a{};
        a.header.msgh_bits = MACH_MSGH_BITS(MACH_MSGH_BITS_REMOTE(in.ask.header.msgh_bits), 0) | MACH_MSGH_BITS_COMPLEX;
        a.header.msgh_size = sizeof a;
        a.header.msgh_remote_port = reply;
        a.header.msgh_local_port = MACH_PORT_NULL;
        a.header.msgh_id = kAsk + 1;
        a.body.msgh_descriptor_count = 1;
        a.port.name = port;
        a.port.disposition = MACH_MSG_TYPE_MOVE_SEND;
        a.port.type = MACH_MSG_PORT_DESCRIPTOR;
        a.period = audio_priority::devicePeriod();
        // A helper that went away meanwhile: the answer (and the right in it) is dropped.
        if (mach_msg(&a.header, MACH_SEND_MSG | MACH_SEND_TIMEOUT, sizeof a, 0, MACH_PORT_NULL, 1000, MACH_PORT_NULL) != MACH_MSG_SUCCESS)
            mach_msg_destroy(&a.header);
    }
}

}  // namespace

std::string serve() {
    static std::once_flag once;
    static std::string name;
    std::call_once(once, [] {
        const std::string want = "com.togeda.workgroup." + std::to_string(getpid());
        mach_port_t service = MACH_PORT_NULL;
        // Deprecated for launchd jobs, still how an app offers a port to processes it starts (Chromium does the same).
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        if (bootstrap_check_in(bootstrap_port, want.c_str(), &service) != KERN_SUCCESS) return;
#pragma clang diagnostic pop
        std::thread([service] {
            audio_priority::utility();
            answerLoop(service);
        }).detach();
        name = want;
    });
    return name;
}

bool fetch(const std::string& service) {
    if (service.empty()) return false;
    mach_port_t server = MACH_PORT_NULL;
    if (bootstrap_look_up(bootstrap_port, service.c_str(), &server) != KERN_SUCCESS) return false;
    mach_port_t reply = MACH_PORT_NULL;
    if (mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &reply) != KERN_SUCCESS) {
        mach_port_deallocate(mach_task_self(), server);
        return false;
    }
    union {
        Ask ask;
        AnswerIn in;
    } m{};
    m.ask.header.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE);
    m.ask.header.msgh_size = sizeof(Ask);
    m.ask.header.msgh_remote_port = server;
    m.ask.header.msgh_local_port = reply;
    m.ask.header.msgh_id = kAsk;
    const kern_return_t kr = mach_msg(&m.ask.header, MACH_SEND_MSG | MACH_RCV_MSG | MACH_SEND_TIMEOUT | MACH_RCV_TIMEOUT,
                                      sizeof(Ask), sizeof m.in, reply, 1000, MACH_PORT_NULL);
    mach_port_deallocate(mach_task_self(), server);
    mach_port_mod_refs(mach_task_self(), reply, MACH_PORT_RIGHT_RECEIVE, -1);
    if (kr != MACH_MSG_SUCCESS) return false;
    const Answer& a = m.in.answer;
    if (!(a.header.msgh_bits & MACH_MSGH_BITS_COMPLEX) || a.body.msgh_descriptor_count != 1) {
        mach_msg_destroy(&m.in.answer.header);
        return false;
    }
    const mach_port_t port = a.port.name;
    if (port == MACH_PORT_NULL) {
        audio_priority::clearDevice();
        return true;
    }
    bool ok = false;
    if (__builtin_available(macOS 11.0, *)) {
        if (os_workgroup_t wg = os_workgroup_create_with_port("com.togeda.device", port)) {
            audio_priority::setDevice(wg, a.period);  // retains it
            os_release(wg);
            ok = true;
        }
    }
    mach_port_deallocate(mach_task_self(), port);
    return ok;
}

#else

std::string serve() { return {}; }
bool fetch(const std::string&) { return false; }

#endif

}  // namespace bridge::workgroup
