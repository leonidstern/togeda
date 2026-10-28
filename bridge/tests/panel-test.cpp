// Prints what the window shows in every state DAW_BRIDGE_SNAPSHOT_STATE knows,
// and checks the layout rules: three rows, at most two buttons, no empty status.
#include <cstdio>
#include <cstdlib>

#include "Panel.h"

using namespace bridge;

int main() {
    const char* states[] = {"waiting", "tab", "ending", "paused", "connected", "browsers", "another",
                            "scanning", "skipped", "empty", "error", "update"};
    int bad = 0;
    for (bool menu : {false, true}) {
        for (const char* s : states) {
            PanelInput in;
            in.menu = menu;
            if (!fakePanelState(s, in)) return std::printf("unknown state %s\n", s), 1;
            const PanelView v = makePanel(in);
            std::printf("== %s%s\n  [%d] %s\n", s, menu ? " (menu)" : "", int(v.dot), v.status.c_str());
            if (v.hero == PanelHero::Code)
                std::printf("  code %s  left %.2f %s\n", v.code.c_str(), v.codeLeft, v.codeNote.c_str());
            if (v.hero == PanelHero::Message) std::printf("  %s\n", v.message.c_str());
            for (const auto& b : v.browsers) std::printf("  %s / %s\n", b.title.c_str(), b.detail.c_str());
            if (!v.moreBrowsers.empty()) std::printf("  %s\n", v.moreBrowsers.c_str());
            for (const auto& b : v.buttons) std::printf("  [%s]%s", b.title.c_str(), b.primary ? "*" : "");
            std::printf("\n  %s\n", v.instruction.c_str());
            for (const auto& r : v.rows)
                std::printf("  %-8s %s%s%s\n", r.label.c_str(), r.value.c_str(), r.hasLink ? " · " : "",
                            r.hasLink ? r.link.title.c_str() : "");
            std::printf("  %s", v.footer.c_str());
            for (const auto& b : v.footerButtons) std::printf("  [%s]", b.title.c_str());
            std::printf("\n");
            if (v.rows.size() != 3 || v.buttons.size() > 2 || v.buttons.empty() || v.status.empty() ||
                v.footerButtons.empty() || v.footerButtons.size() > 2)
                ++bad, std::printf("  ^ breaks the layout\n");
        }
    }
    PanelInput in;
    fakePanelState("skipped", in);
    std::printf("== skipped report\n%s\n", skippedReport(in.st).c_str());
    return bad ? 1 : 0;
}
