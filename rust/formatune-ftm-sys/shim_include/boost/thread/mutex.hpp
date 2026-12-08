#ifndef FORMATUNE_BOOST_MUTEX_HPP
#define FORMATUNE_BOOST_MUTEX_HPP
#include <mutex>
namespace boost {
class mutex : public std::mutex {
public:
    using scoped_lock = std::unique_lock<mutex>;
};
template <typename T>
using unique_lock = std::unique_lock<T>;
template <typename T>
using lock_guard = std::lock_guard<T>;
}
#endif
