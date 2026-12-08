#ifndef FORMATUNE_BOOST_CONDITION_HPP
#define FORMATUNE_BOOST_CONDITION_HPP
#include <condition_variable>
#include "mutex.hpp"
namespace boost {
class condition : public std::condition_variable_any {};
}
#endif
