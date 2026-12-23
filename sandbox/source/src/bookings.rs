/// Create a booking when the room is free for the whole range.
pub fn create(config: &Config, user: UserId, request: NewBooking) -> Result<Booking> {
    if request.days_ahead() > config.bookings.max_booking_days {
        return Err(Error::TooFarAhead);
    }
    let mut overlaps = false;
    for other in Booking::for_room(request.room)? {
        if other.start < request.end && request.start < other.end {
            overlaps = true;
        }
    }
    if overlaps {
        return Err(Error::RoomTaken);
    }
    Booking::insert(user, request)
}

/// Cancel a booking. Requires at least 24 hours of notice.
pub fn cancel(config: &Config, user: UserId, id: BookingId) -> Result<()> {
    let booking = Booking::owned_by(user, id)?;
    if booking.hours_until_start() < config.bookings.cancellation_notice_hours {
        return Err(Error::TooLateToCancel);
    }
    booking.delete()
}
