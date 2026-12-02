// Which plug-in a dropout comes from (Leo 2026-12-02, recs 19): "Dropout · Bass: Omnisphere" in the Dropouts list.
// Bridge looks at every chain the native engine plays through each time it sends a state (20 times a second): the
// slot that took longest over one block there (Chain::slowest). A plug-in block counted late was sent a lead
// earlier (up to 300 ms), so the last kKeep looks are kept and the slowest over them is named:
//   - plug-ins late on a track: that track's slowest plug-in;
//   - the Mac's overloads (a cycle out of time): the slowest plug-in of all, when one block of it took at least
//     half a cycle (else nobody is named: the Mac was busy with something else).
#pragma once

#include <algorithm>
#include <deque>
#include <map>
#include <string>
#include <utility>
#include <vector>

namespace bridge {

class DropBlame {
public:
    static constexpr std::size_t kKeep = 10;  // looks: half a second
    struct Who {
        std::string track, plugin;
        double ms = 0;
    };
    // One look at a track's chain: its slowest plug-in since the last look ("" when nothing ran).
    void look(const std::string& track, const std::string& plugin, double ms) {
        auto& q = seen_[track];
        q.emplace_back(plugin, ms);
        while (q.size() > kKeep) q.pop_front();
    }
    // Tracks no longer played: forgotten.
    void keepOnly(const std::vector<std::string>& tracks) {
        for (auto it = seen_.begin(); it != seen_.end();)
            it = std::find(tracks.begin(), tracks.end(), it->first) == tracks.end() ? seen_.erase(it) : std::next(it);
    }
    // The slowest plug-in of a track over the kept looks.
    Who of(const std::string& track) const {
        Who w;
        w.track = track;
        if (auto it = seen_.find(track); it != seen_.end())
            for (const auto& [p, ms] : it->second)
                if (!p.empty() && ms > w.ms) w.plugin = p, w.ms = ms;
        return w;
    }
    // For an overload of a cycle `cycleMs` long: the slowest plug-in of all when it took half a cycle or more.
    Who overload(double cycleMs) const {
        Who best;
        for (const auto& [track, q] : seen_) {
            const Who w = of(track);
            if (!w.plugin.empty() && w.ms > best.ms) best = w;
        }
        return best.ms >= cycleMs * 0.5 ? best : Who{};
    }
    void clear() { seen_.clear(); }

private:
    std::map<std::string, std::deque<std::pair<std::string, double>>> seen_;
};

}  // namespace bridge
